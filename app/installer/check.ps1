# The whole way, on a clean Windows: install, two "PCs", code, desktop, remove.
$ErrorActionPreference = 'Stop'
$exe = "$env:ProgramFiles\Nremote\Nremote.exe"
$main = "$env:ProgramData\Nremote"; $two = "$env:RUNNER_TEMP\two"
New-Item -ItemType Directory -Force shots, $two | Out-Null
function Ctl($dir, $port, $op) {
  $j = $op | ConvertTo-Json -Compress
  $si = [Diagnostics.ProcessStartInfo]::new($exe); 'ctl', $dir, "$port", $j | % { $si.ArgumentList.Add($_) }
  $si.RedirectStandardOutput = $true; $si.RedirectStandardError = $true; $si.StandardOutputEncoding = [Text.Encoding]::UTF8
  $p = [Diagnostics.Process]::Start($si); $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit(100000)) { $p.Kill(); throw "ctl $j hangs" }; $o = $o.Result; $e = $e.Result
  if ($p.ExitCode) { throw "ctl $j : $e" }
  $o | ConvertFrom-Json
}
function Until($what, $sec, $f) {
  $t = Get-Date
  while (((Get-Date) - $t).TotalSeconds -lt $sec) { try { $r = & $f; if ($r) { "OK  $what ($([int]((Get-Date) - $t).TotalSeconds) s)" | Out-Host; return $r } } catch { $last = $_ }; Start-Sleep 1 }
  throw "FAILED: $what $last"
}
function Shot($name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [Windows.Forms.SystemInformation]::VirtualScreen
  $i = [Drawing.Bitmap]::new($b.Width, $b.Height); $g = [Drawing.Graphics]::FromImage($i)
  $g.CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$PWD\shots\$name.png")
}
$log = { Get-Content "$main\nremote.log" -ErrorAction SilentlyContinue }
try {
  # As on a normal PC: these machines come with the firewall off.
  Set-NetFirewallProfile -All -Enabled True -DefaultOutboundAction Allow
  # Not -Wait: that also waits for everything the installer leaves running.
  $p = Start-Process installer\out\Nremote-setup.exe "/VERYSILENT /SUPPRESSMSGBOXES /LOG=$PWD\setup.log" -PassThru
  if (-not $p.WaitForExit(240000)) { throw 'the installer hangs' }
  "installer: $($p.ExitCode)"
  if ((Get-Service Nremote).Status -ne 'Running') { throw 'service' }
  $a = { Ctl $main 47823 @{op = 'view'} }; $b = { Ctl $two 47900 @{op = 'view'} }
  $null = Until 'service answers and shows a code' 60 { (& $a).code }
  $null = Until 'engine takes its settings' 240 { (& $log) -match 'engine ready' }
  "engine from the network:"; & icacls $main; & icacls "$main\ui.key"; & icacls "$main\state.json"

  $env:NREMOTE_NAME = 'AL-DOILEA'
  $n = Start-Process $exe "node `"$two`" 47900" -PassThru
  $code = Until 'second PC shows a code' 60 { (& $b).code }
  try { Ctl $main 47823 @{op = 'peek'; code = 'ABCDE-23456'}; throw 'x' } catch { if ("$_" -notmatch 'code') { throw "a wrong code must be refused: $_" } else { 'OK  wrong code refused' } }
  $name = Until 'code leads to the second PC' 90 { Ctl $main 47823 @{op = 'peek'; code = $code} }
  if ($name -ne 'AL-DOILEA') { throw "name: $name" }
  $null = Ctl $main 47823 @{op = 'add'; code = $code}
  $null = Until 'both see each other on' 60 { (& $a).peers[0].status -eq 'on' -and (& $b).peers[0].status -eq 'on' }
  if ((& $a).code -or (& $b).code) { throw 'the code must be gone' }
  "relay: $((& $a).peers[0].relay)"

  $gfx = "$env:APPDATA\Nremote\graphics.txt"
  foreach ($way in 0, 1, 2) {
    Remove-Item $gfx -ErrorAction SilentlyContinue
    $env:NREMOTE_WAY = "$way"; $w = Start-Process $exe -PassThru; Start-Sleep 9; Shot "window$way"
    "way ${way}: $(Get-Content $gfx -ErrorAction SilentlyContinue)"
    Get-Process Nremote | Where-Object { $_.MainWindowTitle } | Stop-Process
  }
  Remove-Item Env:NREMOTE_WAY
  # As if a graphics driver had crashed the last time.
  Set-Content $gfx '0 started'; Start-Process $exe; Start-Sleep 9; Shot 'window'
  if ((Get-Content $gfx) -notmatch '1 ok') { throw "after a crash: $(Get-Content $gfx)" }
  'OK  the window opens another way after a crash'
  # From the second PC to the desktop of the first, through the link.
  $id = (& $b).peers[0].id
  $o = Ctl $two 47900 @{op = 'open'; id = $id}
  $look = @{id = $id; name = 'Laptop ASUS'; exe = $exe; en = $false; dark = $false; all = $false; log = "$PWD\shots\bar.txt"}
  $about = "$env:LOCALAPPDATA\Nremote\desktop\$($o.port).json"; New-Item -ItemType Directory -Force (Split-Path $about) | Out-Null
  $look | ConvertTo-Json | Set-Content $about
  "locked: $($o.locked)"
  if ((Get-FileHash "$env:ProgramFiles\RustDesk\data\app.so").Hash -ne (Get-FileHash installer\desktop\app.so).Hash) { throw 'our desktop window is not in place' }
  Start-Process "$env:ProgramFiles\RustDesk\rustdesk.exe" "--connect 127.0.0.1:$($o.port) --password $($o.password)"
  Start-Process $exe "session $($o.port) $id `"Laptop ASUS`""
  foreach ($i in 1..5) { Start-Sleep 2; Shot "start$i" }; Start-Sleep 10; Shot 'desktop'
  $null = Until 'the desktop window has our name' 20 { (Get-Process rustdesk).MainWindowTitle -contains 'Laptop ASUS - Nremote' }
  Get-NetTCPConnection -RemotePort $o.port -ErrorAction SilentlyContinue | Format-Table | Out-Host
  Get-NetTCPConnection -RemotePort 21118 -ErrorAction SilentlyContinue | Format-Table | Out-Host
  Add-Type -Name W -Namespace N -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr FindWindowW(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, System.IntPtr e);
[DllImport("user32.dll")] public static extern bool PostMessageW(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")] public static extern System.IntPtr SendMessageW(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);
public delegate bool Each(System.IntPtr h, System.IntPtr p);
[DllImport("user32.dll")] static extern bool EnumWindows(Each f, System.IntPtr p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(System.IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(System.IntPtr h, System.Text.StringBuilder s, int n);
[StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
[DllImport("user32.dll")] static extern bool GetWindowRect(System.IntPtr h, out R r);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint p);
[DllImport("user32.dll")] static extern bool GetLayeredWindowAttributes(System.IntPtr h, out uint k, out byte a, out uint f);
// What a user could see of the engine besides desktops: every look at the screen for a while.
public static string Seen(int ms) {
  var found = new System.Collections.Generic.Dictionary<string, int>(); int looks = 0;
  var w = System.Diagnostics.Stopwatch.StartNew();
  while (w.ElapsedMilliseconds < ms) {
    looks++;
    EnumWindows((h, p) => {
      if (!IsWindowVisible(h)) return true;
      var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64); var n = c.ToString();
      if (n != "FLUTTER_RUNNER_WIN32_WINDOW" && n != "RustdeskMultiWindow") return true;
      var t = new System.Text.StringBuilder(256); GetWindowTextW(h, t, 256); var s = t.ToString();
      if (s.Contains("Remote Desktop") || s.EndsWith(" - Nremote")) return true;
      uint k, f; byte a; if (GetLayeredWindowAttributes(h, out k, out a, out f) && a == 0) return true;
      R q; GetWindowRect(h, out q); uint pid; GetWindowThreadProcessId(h, out pid);
      var key = n + " [" + s + "] pid " + pid + " " + q.l + "," + q.t + "," + q.r + "," + q.b; int v; found.TryGetValue(key, out v); found[key] = v + 1; return true;
    }, System.IntPtr.Zero);
    System.Threading.Thread.Sleep(2);
  }
  // Two looks are some 4 ms: over before the screen is drawn again.
  var r = ""; foreach (var e in found) if (e.Value > 2) r += e.Key + " x" + e.Value + "; ";
  return r == "" ? "nothing in " + looks + " looks" : "SEEN " + r + "of " + looks;
}
'@
  $desk = [N.W]::FindWindowW([NullString]::Value, 'Laptop ASUS - Nremote')
  # A key press lets a background program change the front window.
  [N.W]::keybd_event(0x12, 0, 0, 0); $null = [N.W]::SetForegroundWindow($desk); [N.W]::keybd_event(0x12, 0, 2, 0); Start-Sleep 2; Shot 'desktop'
  # The bar: over the desktop near its top edge, in the middle.
  Add-Type -Name M -Namespace N -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out R r);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, System.IntPtr e);
[DllImport("user32.dll")] static extern bool GetCursorPos(out long p);
[DllImport("user32.dll")] static extern System.IntPtr WindowFromPoint(long p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(System.IntPtr h, System.Text.StringBuilder s, int n);
static string At() { long p; GetCursorPos(out p); var c = new System.Text.StringBuilder(64); GetClassNameW(WindowFromPoint(p), c, 64); return (int)(p & 0xffffffff) + "," + (int)(p >> 32) + " " + c + "; "; }
// The desktop shown is this very PC, so the pointer may be pulled about: moved in steps, as by hand.
public static string To(int x, int y) { var s = At(); for (int i = 6; i >= 0; i--) { SetCursorPos(x - i, y); System.Threading.Thread.Sleep(40); } s += At(); System.Threading.Thread.Sleep(500); return s + At(); }
public static void Click() { mouse_event(2, 0, 0, 0, System.IntPtr.Zero); System.Threading.Thread.Sleep(60); mouse_event(4, 0, 0, 0, System.IntPtr.Zero); System.Threading.Thread.Sleep(900); }
'@
  $r = New-Object 'N.M+R'; $null = [N.M]::GetWindowRect($desk, [ref]$r); "desktop window: $($r.l),$($r.t) - $($r.r),$($r.b)"
  $mid = [int](($r.l + $r.r) / 2); $y = $r.t + 57
  # Until its first click the window doesn't hear of the pointer.
  [N.M]::To($mid, $r.t + 400); [N.M]::Click(); Start-Sleep 2
  Shot 'bar-grip'; [N.M]::To($mid, $r.t + 36); Start-Sleep 1; Shot 'bar'
  # With one screen: fit, full, files, menu, close.
  [N.M]::To($mid + 37, $y); [N.M]::Click(); Shot 'bar-menu'; [N.M]::Click()
  [N.M]::To($mid - 5, $y); [N.M]::Click()
  $null = Until 'the bar opens the files of that PC' 20 { (Get-Process Nremote).MainWindowTitle -match '^Laptop ASUS - Fi' }
  Start-Sleep 5; Shot 'session-files'
  Get-Process Nremote | Where-Object MainWindowTitle -match '^Laptop ASUS - Fi' | Stop-Process
  # The engine's own transfer, as from its menu.
  Start-Process "$env:ProgramFiles\RustDesk\rustdesk.exe" "--file-transfer 127.0.0.1:$($o.port) --password $($o.password)"
  Get-CimInstance Win32_Process -Filter "Name='rustdesk.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" -replace '--password.*' }
  $seen = [N.W]::Seen(6000); "file transfer: $seen"; if ($seen -match 'SEEN') { throw 'their file transfer flashes' }
  $null = Until "the engine's own transfer opens ours instead" 40 { (Get-Process Nremote).MainWindowTitle -match '^Laptop ASUS - Fi' }
  Start-Sleep 3
  if ((Get-Process rustdesk).MainWindowTitle -match 'File Transfer') { throw 'theirs is still open' }
  Get-Process Nremote | Where-Object MainWindowTitle -match '^Laptop ASUS - Fi' | Stop-Process
  $null = Until 'desktop goes through Nremote' 20 { Get-NetTCPConnection -RemotePort 21118 -State Established -ErrorAction SilentlyContinue }
  & powercfg /requests | Out-Host
  Get-Process rustdesk | Select-Object Id, SessionId, MainWindowTitle | Out-Host

  $out = Get-NetTCPConnection -OwningProcess (Get-Process rustdesk).Id -ErrorAction SilentlyContinue | Where-Object { $_.State -eq 'Established' -and $_.RemoteAddress -notin '127.0.0.1', '::1' }
  if ($out) { $out | Out-Host; throw 'the engine talks to the internet' }
  if ((Get-NetFirewallRule -DisplayName 'Nremote engine').Count -ne 2) { throw 'firewall rules' }
  'OK  the engine talks to nobody but Nremote'
  if (((& $a).guests -join ',') -ne 'AL-DOILEA') { throw "guests: $((& $a).guests)" }
  'OK  this PC knows who is on its desktop'
  "windows: $((Get-Process rustdesk | Where-Object MainWindowTitle | ForEach-Object MainWindowTitle) -join ' | ')"

  # --- files, through the link, there and back
  $f1 = "$env:RUNNER_TEMP\f1"; $f2 = "$env:RUNNER_TEMP\f2"; $f3 = "$env:RUNNER_TEMP\f3"
  New-Item -ItemType Directory -Force "$f1\Dosar șț\gol", $f2, $f3 | Out-Null
  $r = [byte[]]::new(150MB); [Random]::new(7).NextBytes($r); [IO.File]::WriteAllBytes("$f1\Dosar șț\mare.bin", $r)
  1..300 | ForEach-Object { Set-Content "$f1\Dosar șț\mic $_.txt" "fișier $_" }
  function Copy-Far($way, $src, $dst) {
    $si = [Diagnostics.ProcessStartInfo]::new($exe); 'copy', $two, '47900', $id, $way, $src, 'Dosar șț', $dst | % { $si.ArgumentList.Add($_) }
    $si.RedirectStandardOutput = $true; $si.RedirectStandardError = $true
    $p = [Diagnostics.Process]::Start($si); if (-not $p.WaitForExit(120000)) { throw 'copy hangs' }
    if ($p.ExitCode) { throw "copy: $($p.StandardError.ReadToEnd())" }; $p.StandardOutput.ReadToEnd().Trim()
  }
  "to the other PC: $(Copy-Far to $f1 $f2)"; "again, all identical: $(Copy-Far to $f1 $f2)"; "back: $(Copy-Far from $f2 $f3)"
  $sum = { param($d) (Get-ChildItem $d -Recurse -File | Sort-Object FullName | Get-FileHash).Hash -join '' }
  if ((& $sum $f1) -ne (& $sum $f3) -or -not (Test-Path "$f3\Dosar șț\gol")) { throw 'copied files differ' }
  if (Get-ChildItem $f2, $f3 -Recurse -Filter *nremote-part) { throw 'leftovers' }
  'OK  302 files there and back, identical'
  $w = Start-Process $exe 'demo files' -PassThru; Start-Sleep 6; Shot 'files'; $w | Stop-Process

  $null = Ctl $main 47823 @{op = 'rename'; id = $(& $a).peers[0].id; name = 'Garaj șț'}
  $null = Until 'a new name shows on both' 20 { (& $a).peers[0].name -eq 'Garaj șț' -and (& $b).name -eq 'Garaj șț' }

  # Closing the desktop leaves nothing of the engine on screen.
  $null = [N.W]::PostMessageW($desk, 0x10, 0, 0)
  $seen = [N.W]::Seen(6000); "closing: $seen"; Shot 'closed'; if ($seen -match 'SEEN') { throw 'their main window flashes' }
  $left = @(Get-Process rustdesk | Where-Object MainWindowTitle)
  if ($left) { throw "still on screen: $($left.MainWindowTitle)" }
  'OK  closing the desktop leaves no RustDesk window'
  # The X keeps the program near the clock; starting it again shows the window.
  $m = [N.W]::FindWindowW([NullString]::Value, 'Nremote')
  $null = [N.W]::PostMessageW($m, 0x10, 0, 0); Start-Sleep 3
  if ([N.W]::IsWindowVisible($m) -or [N.W]::FindWindowW('NremoteTray', [NullString]::Value) -eq [IntPtr]::Zero) { throw 'X should hide the window' }
  Start-Process $exe; Start-Sleep 4
  if (-not [N.W]::IsWindowVisible($m)) { throw 'the window did not come back' }
  $null = [N.W]::PostMessageW($m, 0x10, 0, 0); Start-Sleep 2
  'OK  X hides near the clock, a new start brings the window back'
  # A desktop again, for what follows.
  Start-Process "$env:ProgramFiles\RustDesk\rustdesk.exe" "--connect 127.0.0.1:$($o.port) --password $($o.password)"
  Start-Process $exe "session $($o.port) $id `"Laptop ASUS`""; Start-Sleep 15

  $null = Until 'no RustDesk icon near the clock' 15 { -not (Get-CimInstance Win32_Process -Filter "Name='rustdesk.exe'" | Where-Object CommandLine -match '--tray') }
  if (-not (Get-NetTCPConnection -RemotePort 21118 -State Established -ErrorAction SilentlyContinue)) { throw 'desktop closed too' }
  $null = Ctl $main 47823 @{op = 'stay'; on = $true}; if (-not (& $a).stay) { throw 'stay' }
  $null = Ctl $main 47823 @{op = 'stay'; on = $false}
  $null = Ctl $main 47823 @{op = 'wake'; id = (& $a).peers[0].id}
  # The other PC goes away; a waiting desktop connection must get through once it is back.
  # Gone for a short and for a long time: the old link looks alive, or is known to be dead.
  foreach ($away in 1, 5, 12, 25) {
    Stop-Service Nremote; Start-Sleep 1
    $tcp = [Net.Sockets.TcpClient]::new('127.0.0.1', $o.port); $tcp.ReceiveTimeout = 60000
    Start-Sleep $away; Start-Service Nremote; $t = Get-Date
    if ($tcp.GetStream().ReadByte() -lt 0) { throw 'the waiting connection was dropped' }
    "OK  away $away s: the waiting desktop gets through in $([int]((Get-Date) - $t).TotalSeconds) s"; $tcp.Close(); Start-Sleep 3
  }
  $null = Until 'link comes back after a restart' 90 { (& $a).peers[0].status -eq 'on' }

  # This PC asks before it lets anyone in: no, silence, yes.
  Get-Process rustdesk | Where-Object MainWindowTitle | Stop-Process -ErrorAction SilentlyContinue
  $null = Until 'nobody on the desktop' 30 { -not (& $a).guests }
  $null = Until 'the second PC is linked too' 60 { (& $b).peers[0].status -eq 'on' }
  $null = Ctl $main 47823 @{op = 'asks'; on = $true}; if (-not (& $a).asks) { throw 'asks' }
  function Knock { $script:si = "{`"op`":`"open`",`"id`":`"$id`"}"; Start-Process $exe "ctl `"$two`" 47900 $($si -replace '"', '\"')" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\k.out" -RedirectStandardError "$env:RUNNER_TEMP\k.err" }
  function Door { Until 'a small window asks who may get in' 20 { Get-Process Nremote | Where-Object MainWindowTitle -match 'AL-DOILEA|Garaj' | Where-Object MainWindowTitle -match 'conecteze' } }
  function Asked($p) { $null = $p.Handle; if (-not $p.WaitForExit(60000)) { throw 'no answer comes back' }; $p.ExitCode }
  $k = Knock; $d = Door; Start-Sleep 2; Shot 'knock'
  $null = [N.W]::PostMessageW($d.MainWindowHandle, 0x10, 0, 0)
  if (-not (Asked $k) -or (Get-Content "$env:RUNNER_TEMP\k.err" -Raw) -notmatch 'refused') { throw 'no must mean no' }
  try { $null = Copy-Far from $f2 "$env:RUNNER_TEMP\f4"; throw 'x' } catch { if ("$_" -notmatch 'refused') { throw "files must be refused too: $_" } }
  $t1 = [Net.Sockets.TcpClient]::new('127.0.0.1', $o.port); $t1.ReceiveTimeout = 4000
  try { $n1 = $t1.GetStream().ReadByte() } catch { $n1 = -1 }; $t1.Close(); if ($n1 -ge 0) { throw 'the desktop itself must be closed as well' }
  'OK  no means no, for files too'
  Start-Sleep 22
  if ((Get-Process Nremote).MainWindowTitle -match 'conecteze') { throw 'a waiting desktop must not ask' }
  $k = Knock; $null = Door
  if (-not (Asked $k) -or (Get-Content "$env:RUNNER_TEMP\k.err" -Raw) -notmatch 'refused') { throw 'silence must mean no' }
  $null = Until 'the question goes away by itself' 15 { -not (Get-Process Nremote | Where-Object MainWindowTitle -match 'conecteze') }
  Start-Sleep 22
  $k = Knock; $d = Door; Start-Sleep 2
  $null = [N.W]::SetForegroundWindow($d.MainWindowHandle); $r = New-Object 'N.M+R'; $null = [N.M]::GetWindowRect($d.MainWindowHandle, [ref]$r)
  $null = [N.M]::To($r.r - 60, $r.b - 50); [N.M]::Click()
  if (Asked $k) { throw "yes must mean yes: $(Get-Content "$env:RUNNER_TEMP\k.err" -Raw)" }
  "files after a yes: $(Copy-Far from $f2 "$env:RUNNER_TEMP\f4")"
  'OK  yes lets in, without a second question'
  # Always, from the question itself; then a PIN.
  $null = Ctl $main 47823 @{op = 'asks'; on = $false}; $null = Ctl $main 47823 @{op = 'asks'; on = $true}
  $k = Knock; $d = Door; Start-Sleep 2; Shot 'knock-always'
  $null = [N.W]::SetForegroundWindow($d.MainWindowHandle); $null = [N.M]::GetWindowRect($d.MainWindowHandle, [ref]$r)
  $null = [N.M]::To($r.r - 122, $r.b - 50); [N.M]::Click()
  if (Asked $k) { throw 'always must let in' }
  $far = (& $a).peers[0].id
  if ((& $a).always -notcontains $far) { throw "always isn't kept: $((& $a).always)" }
  $null = Ctl $main 47823 @{op = 'asks'; on = $false}; $null = Ctl $main 47823 @{op = 'asks'; on = $true}
  $k = Knock; if (Asked $k) { throw 'always must need no question' }
  'OK  always: no more questions for that one'
  $null = Ctl $main 47823 @{op = 'setpin'; new = '271828'}
  foreach ($op in @{op = 'asks'; on = $false}, @{op = 'always'; id = $far; on = $true}, @{op = 'setpin'; new = '111111'}) {
    try { $null = Ctl $main 47823 $op; throw 'x' } catch { if ("$_" -notmatch 'pin: wrong') { throw "must ask for the PIN: $_" } }
  }
  $null = Ctl $main 47823 @{op = 'always'; id = $far; on = $false; pin = '271828'}
  $null = Ctl $main 47823 @{op = 'asks'; on = $false; pin = '271828'}; $null = Ctl $main 47823 @{op = 'asks'; on = $true; pin = '271828'}
  if ((Ctl $two 47900 @{op = 'pin'; id = $id; pin = ''}) -ne 'has') { throw 'has a PIN' }
  $k = Knock; $null = Door
  if ((Ctl $two 47900 @{op = 'pin'; id = $id; pin = '000000'}) -ne 'no') { throw 'wrong PIN' }
  if ($k.HasExited) { throw 'still waiting after a wrong PIN' }
  if ((Ctl $two 47900 @{op = 'pin'; id = $id; pin = '271828'}) -ne 'yes') { throw 'right PIN' }
  if (Asked $k) { throw 'the PIN must let in' }
  "files with the PIN: $(Copy-Far from $f2 "$env:RUNNER_TEMP\f5")"
  $null = Until 'the question is gone too' 15 { -not (Get-Process Nremote | Where-Object MainWindowTitle -match 'conecteze') }
  if ((Get-Content "$main\state.json" -Raw) -match '271828') { throw 'the PIN lies in the file' }
  Start-Sleep 63
  $k = Knock; $d = Door; $null = [N.W]::PostMessageW($d.MainWindowHandle, 0x10, 0, 0); if (-not (Asked $k)) { throw 'after a PIN it asks again' }
  'OK  the PIN lets in, for this time only'
  foreach ($i in 1..5) { $x = Ctl $two 47900 @{op = 'pin'; id = $id; pin = '000000'} }
  if ((Ctl $two 47900 @{op = 'pin'; id = $id; pin = '271828'}) -ne 'wait') { throw 'guessing must be stopped' }
  $null = Ctl $main 47823 @{op = 'setpin'; pin = '271828'; new = ''}; $null = Ctl $main 47823 @{op = 'asks'; on = $false}
  'OK  guessing is stopped there, not here'
  # The engine's own windows stay away by themselves, without our icon's help.
  Get-CimInstance Win32_Process -Filter "Name='Nremote.exe'" | Where-Object { $_.SessionId -ne 0 -and $_.CommandLine -notmatch ' node ' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
  Get-Process rustdesk | Where-Object SessionId -ne 0 | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep 8
  $o = Ctl $two 47900 @{op = 'open'; id = $id}
  Start-Process "$env:ProgramFiles\RustDesk\rustdesk.exe" "--connect 127.0.0.1:$($o.port) --password $($o.password)"
  $seen = [N.W]::Seen(20000); "alone: $seen"; Shot 'alone'
  if (-not (Get-CimInstance Win32_Process -Filter "Name='rustdesk.exe'" | Where-Object CommandLine -match '--cm')) { throw 'nothing to hide: not connected' }
  if ($seen -match 'FLUTTER_RUNNER') { throw 'their little window shows' }
  'OK  no RustDesk window on the PC someone is connected to'
  Get-Process rustdesk | Where-Object MainWindowTitle | Stop-Process -ErrorAction SilentlyContinue
  $null = Ctl $main 47823 @{op = 'remove'; id = (& $a).peers[0].id}
  $null = Until 'removed PC starts over with a code' 60 { (& $b).code -and -not (& $b).peers }
  if ((& $a).peers) { throw 'still listed' }

  # --- updates, from a pretend noraz.ro
  Get-Process rustdesk -ErrorAction SilentlyContinue | Where-Object MainWindowTitle | Stop-Process -Force
  Get-Process Nremote | Where-Object SessionId -ne 0 | Stop-Process -Force
  Start-Process $exe 'tray'; Start-Sleep 5
  if ((Get-Process Nremote).MainWindowTitle -contains 'Nremote') { throw 'tray start must be hidden' }
  $www = "$env:RUNNER_TEMP\www"; New-Item -ItemType Directory -Force $www | Out-Null
  $srv = Start-Process python "installer\fake_site.py `"$www`"" -PassThru -NoNewWindow
  function Offer($file, $build, [switch]$Spoil) {
    Remove-Item "$www\version.json" -ErrorAction SilentlyContinue
    Copy-Item $file "$www\setup" -Force
    $m = python ..\tool\release.py sign "9.9.$build" $build $file
    if ($Spoil) { $m = $m -replace '"build": \d+', '"build": 999999' }
    Set-Content "$www\version.json" $m
  }
  $app = (Get-FileHash $exe).Hash
  Set-Content "$main\update-site.txt" 'http://127.0.0.1:8123/get.php'; Set-Content "$main\update-wait.txt" '45'
  Offer installer\out\Nremote-setup.exe 900001 -Spoil
  Restart-Service Nremote
  $null = Until 'forged update refused' 40 { (& $log) -match 'update: signature' }
  if (Test-Path "$main\pending.json") { throw 'forged update went on' }

  Set-Content "$env:RUNNER_TEMP\bad.iss" "[Setup]`nAppName=x`nAppVersion=1`nDefaultDirName={tmp}`nUninstallable=no`nCreateAppDir=no`nOutputDir=$env:RUNNER_TEMP`nOutputBaseFilename=bad`n[Files]`nSource: `"C:\Windows\System32\whoami.exe`"; DestDir: `"{commonpf64}\Nremote`"; DestName: `"Nremote.exe`"; Flags: ignoreversion; BeforeInstall: Halt`n[Code]`nprocedure Halt; var R: Integer; begin Exec(ExpandConstant('{sys}\sc.exe'), 'stop Nremote', '', 0, ewWaitUntilTerminated, R); Sleep(4000); end;"
  & $env:ISCC /Q "$env:RUNNER_TEMP\bad.iss"; if ($LASTEXITCODE) { throw 'bad.iss' }
  Offer "$env:RUNNER_TEMP\bad.exe" 900002
  $q = Until 'a small window asks about the new version' 40 { Get-Process Nremote | Where-Object MainWindowTitle -match 'versiune' }
  Start-Sleep 3; Shot 'ask'
  if ((Get-FileHash $exe).Hash -ne $app) { throw 'installed before the answer' }
  # Nobody answers (in this check for some seconds, otherwise for a day).
  $null = Until 'broken update is in, without an answer' 90 { (Get-FileHash $exe).Hash -ne $app }
  Remove-Item "$www\version.json"
  $null = Until 'the old version came back by itself' 120 { (Get-FileHash $exe).Hash -eq $app -and (Get-Service Nremote).Status -eq 'Running' -and (& $a).name }

  Set-Content "$main\update-wait.txt" '400'
  # The way back ended the icon too; a user has it from sign-in.
  Start-Process $exe 'tray'; Start-Sleep 5
  Offer installer\out\Nremote-setup.exe 900003
  $null = Until 'asks again for the next version' 60 { (& $a).update_ask }
  $null = Ctl $main 47823 @{op = 'later'}; if ((& $a).update_ask) { throw 'later' }
  Start-Sleep 40; if ((Get-FileHash $exe).Hash -ne $app -or (& $a).update_state -ne 'ready') { throw 'later must wait' }
  'OK  later means later'
  $null = Ctl $main 47823 @{op = 'update'}
  $null = Until 'good update installs at once from the button' 150 { (& $log) -match 'installing 9.9.900003' -and (& $log)[-1] -match 'works' }
  Remove-Item "$www\version.json", "$main\update-site.txt"
  $null = Until 'the icon near the clock is back after the update' 60 { [N.W]::FindWindowW('NremoteTray', [NullString]::Value) -ne [IntPtr]::Zero }
  $null = Until 'and everything runs' 60 { (Get-Service Nremote).Status -eq 'Running' -and (& $a).code -and -not (Test-Path "$main\pending.json") }
  if (-not ((icacls "$main\ui.key") -match 'runneradmin')) { throw 'the user lost access to the window' }
  $srv | Stop-Process
} finally {
  Get-Process Nremote, rustdesk*, engine*, Nremote-setup* -ErrorAction SilentlyContinue | Select-Object Id, SessionId, Name, MainWindowTitle | Out-Host
  Shot 'end'
  '--- log'; & $log; '--- setup'; Get-Content setup.log -Tail 25 -ErrorAction SilentlyContinue
  Get-Content "$env:windir\ServiceProfiles\LocalService\AppData\Roaming\RustDesk\config\RustDesk2.toml" -ErrorAction SilentlyContinue
}
