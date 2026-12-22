# Reads and presses an app's window as assistive technology does, through UI Automation, for checks
# of the native window (native-updates-smoke.mjs): what it names is what a screen reader says. Each
# line read is a request and each line written its answer, both JSON.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Pictured {
  [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr target, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
}
'@
$null = [Pictured]::SetThreadDpiAwarenessContext([IntPtr](-4))
$automation = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]

function Find-Window([int]$process) {
  $condition = New-Object System.Windows.Automation.PropertyCondition($automation::ProcessIdProperty, $process)
  foreach ($window in $automation::RootElement.FindAll($scope::Children, $condition)) {
    if ($window.Current.ClassName -like 'Zed::Window*') { return $window }
  }
  throw "The process $process shows no window."
}
function Get-Elements([int]$process) {
  (Find-Window $process).FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
}

while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $request = $line | ConvertFrom-Json
    $result = switch ($request.action) {
      'names' {
        $names = foreach ($element in Get-Elements $request.process) {
          $kind = $element.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
          if ($element.Current.Name -and (!$request.kind -or $kind -eq $request.kind)) { $element.Current.Name }
        }
        , @($names)
      }
      'press' {
        $element = Get-Elements $request.process | Where-Object { $_.Current.Name -eq $request.name } | Select-Object -First 1
        if (!$element) { throw "There is no $($request.name)." }
        $pattern = $null
        if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) { $pattern.Invoke() }
        elseif ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) { $pattern.Toggle() }
        else { throw "$($request.name) cannot be pressed." }
        $true
      }
      'picture' {
        $handle = [IntPtr](Find-Window $request.process).Current.NativeWindowHandle
        $box = New-Object Pictured+Box
        $null = [Pictured]::GetWindowRect($handle, [ref]$box)
        $picture = New-Object System.Drawing.Bitmap(($box.Right - $box.Left), ($box.Bottom - $box.Top))
        $canvas = [System.Drawing.Graphics]::FromImage($picture)
        $target = $canvas.GetHdc()
        $null = [Pictured]::PrintWindow($handle, $target, 2)
        $canvas.ReleaseHdc($target)
        $picture.Save($request.path)
        $true
      }
      default { throw "Unknown request $($request.action)" }
    }
    $answer = @{ result = $result }
  } catch {
    $answer = @{ error = $_.Exception.Message }
  }
  [Console]::Out.WriteLine((ConvertTo-Json $answer -Compress -Depth 4))
}
