# What scripts/window-health-native-smoke.mjs does on the user's own desktop, briefly and only to
# the window of its QA app: whether anyone used the keyboard or pointer lately, which window is in
# front and putting one back there, choosing an item of the QA app's tray menu with the menu's own
# keyboard handling, whether Ctrl+R is free for other apps, and pressing Ctrl+R.
param(
  [Parameter(Mandatory)][ValidateSet('Idle', 'Foreground', 'Restore', 'Front', 'Tray', 'KeyFree', 'CtrlR')][string]$Action,
  [int]$QAProcessId = 0,
  [long]$Window = 0,
  [string]$Item = ''
)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HealthQA {
  public delegate bool EnumProc(IntPtr h, IntPtr data);
  [StructLayout(LayoutKind.Sequential)] public struct LastInput { public uint Size; public uint Time; }
  // INPUT with its keyboard member, as laid out for 64-bit Windows.
  [StructLayout(LayoutKind.Explicit, Size = 40)] public struct KeyInput {
    [FieldOffset(0)] public uint Type; [FieldOffset(8)] public ushort Vk; [FieldOffset(10)] public ushort Scan;
    [FieldOffset(12)] public uint Flags; [FieldOffset(16)] public uint Time; [FieldOffset(24)] public IntPtr Extra;
  }
  [DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref LastInput info);
  [DllImport("kernel32.dll")] public static extern uint GetTickCount();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint processId);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint to, bool on);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder name, int size);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetMenuString(IntPtr menu, uint item, System.Text.StringBuilder text, int max, uint flags);
  [DllImport("user32.dll", SetLastError = true)] public static extern bool RegisterHotKey(IntPtr h, int id, uint mods, uint vk);
  [DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr h, int id);
  [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint count, KeyInput[] inputs, int size);
  public static uint Idle() {
    var info = new LastInput { Size = (uint)Marshal.SizeOf(typeof(LastInput)) };
    GetLastInputInfo(ref info);
    return GetTickCount() - info.Time;
  }
  public static IntPtr Find(uint processId, string className) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, data) => {
      uint owner;
      GetWindowThreadProcessId(h, out owner);
      if (owner != processId) return true;
      var name = new System.Text.StringBuilder(256);
      GetClassName(h, name, name.Capacity);
      if (name.ToString() == className && (className != "#32768" || IsWindowVisible(h))) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  // Puts a window in front the way a click on it would, from a process that is not in front.
  public static bool Restore(IntPtr h) {
    uint ignored;
    uint front = GetWindowThreadProcessId(GetForegroundWindow(), out ignored);
    uint mine = GetCurrentThreadId();
    AttachThreadInput(mine, front, true);
    BringWindowToTop(h);
    bool done = SetForegroundWindow(h);
    AttachThreadInput(mine, front, false);
    return done;
  }
  public static string KeyFree() {
    bool free = RegisterHotKey(IntPtr.Zero, 77, 0x4002, 0x52);
    int error = Marshal.GetLastWin32Error();
    if (free) UnregisterHotKey(IntPtr.Zero, 77);
    return "{\"free\":" + (free ? "true" : "false") + ",\"error\":" + error + "}";
  }
  public static uint CtrlR() {
    var size = Marshal.SizeOf(typeof(KeyInput));
    var keys = new KeyInput[] {
      new KeyInput { Type = 1, Vk = 0x11 }, new KeyInput { Type = 1, Vk = 0x52 },
      new KeyInput { Type = 1, Vk = 0x52, Flags = 2 }, new KeyInput { Type = 1, Vk = 0x11, Flags = 2 },
    };
    return SendInput((uint)keys.Length, keys, size);
  }
}
'@
function QAApp {
  $app = Get-Process -Id $QAProcessId -ErrorAction SilentlyContinue
  if (!$app -or $app.ProcessName -ne 'agent-studio' -or $app.Path -notlike '*studio-window-health-*') {
    throw 'Only operate the window health QA app.'
  }
  [uint32]$QAProcessId
}
switch ($Action) {
  'Idle' { [HealthQA]::Idle() }
  'Foreground' { [long][HealthQA]::GetForegroundWindow() }
  'Restore' { [HealthQA]::Restore([IntPtr]$Window) }
  'Front' {
    $owner = [uint32]0
    [void][HealthQA]::GetWindowThreadProcessId([HealthQA]::GetForegroundWindow(), [ref]$owner)
    $owner -eq (QAApp)
  }
  'KeyFree' { [HealthQA]::KeyFree() }
  'CtrlR' {
    $owner = [uint32]0
    [void][HealthQA]::GetWindowThreadProcessId([HealthQA]::GetForegroundWindow(), [ref]$owner)
    if ($owner -ne (QAApp)) { throw 'The QA app is not in front.' }
    [HealthQA]::CtrlR()
  }
  'Tray' {
    $pid32 = QAApp
    $tray = [HealthQA]::Find($pid32, 'tray_icon_app')
    if ($tray -eq [IntPtr]::Zero) { throw 'The QA app has no tray icon.' }
    # tray-icon's notification callback message and a right click, as Explorer sends them.
    foreach ($message in 0x204, 0x205) { [void][HealthQA]::PostMessage($tray, 6002, [IntPtr]::Zero, [IntPtr]$message) }
    $deadline = (Get-Date).AddSeconds(10)
    do {
      Start-Sleep -Milliseconds 100
      $menu = [HealthQA]::Find($pid32, '#32768')
    } while ($menu -eq [IntPtr]::Zero -and (Get-Date) -lt $deadline)
    if ($menu -eq [IntPtr]::Zero) { throw 'The tray icon did not open its menu.' }
    $handle = [HealthQA]::SendMessage($menu, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
    $items = @(for ($i = 0; $i -lt [HealthQA]::GetMenuItemCount($handle); $i++) {
        $text = New-Object System.Text.StringBuilder 256
        [void][HealthQA]::GetMenuString($handle, [uint32]$i, $text, 256, 0x400) # MF_BYPOSITION
        $text.ToString()
      })
    $choices = @($items | Where-Object { $_ })
    $index = [array]::IndexOf($choices, $Item)
    if ($index -lt 0) { throw "The tray menu has no $Item item: $($items -join ', ')" }
    for ($i = 0; $i -le $index; $i++) { [void][HealthQA]::PostMessage($menu, 0x0100, [IntPtr]0x28, [IntPtr]::Zero) } # VK_DOWN
    [void][HealthQA]::PostMessage($menu, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) # VK_RETURN
    @{ menu = $items } | ConvertTo-Json -Compress
  }
}
