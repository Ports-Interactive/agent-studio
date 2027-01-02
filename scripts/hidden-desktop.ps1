# Runs an app on a Windows desktop of its own that is never shown, for checks of the real window
# that neither cover what the user does nor take the keyboard from them (hidden-desktop.mjs).
# Each line read is a request and each line written its answer, both JSON. Windows removes the
# desktop once this process and the windows on it are gone.
param([Parameter(Mandatory)][string]$Desktop)
$ErrorActionPreference = 'Stop'
# What is read and written is in every language, whatever the console's own.
[Console]::InputEncoding = [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -ReferencedAssemblies System.Drawing, UIAutomationClient, UIAutomationTypes, WindowsBase @'
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Automation;
public static class HiddenDesktop {
  delegate bool EnumProc(IntPtr window, IntPtr data);
  [StructLayout(LayoutKind.Sequential)]
  struct Box { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)]
  struct GuiThread {
    public int Size, Flags;
    public IntPtr Active, Focus, Capture, Menu, Move, Caret;
    public Box CaretBox;
  }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Startup {
    public int Size;
    public string Reserved, Desktop, Title;
    public int X, Y, Width, Height, Columns, Rows, Fill, Flags;
    public short Show, MoreSize;
    public IntPtr More, Input, Output, Error;
  }
  [StructLayout(LayoutKind.Sequential)]
  struct Started { public IntPtr Process, Thread; public int ProcessId, ThreadId; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
  [DllImport("user32.dll", SetLastError = true)] static extern bool SetThreadDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, EnumProc each, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr window, EnumProc each, IntPtr data);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Box box);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint which);
  [DllImport("user32.dll")] static extern IntPtr GetDesktopWindow();
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiThread info);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("user32.dll")] static extern IntPtr SetActiveWindow(IntPtr window);
  [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr window);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int command);
  [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint kind);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr window, IntPtr target, uint flags);
  [StructLayout(LayoutKind.Sequential)]
  struct Spot { public int X, Y; }
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint command);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Spot point);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window, ref Spot point);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int thread);
  [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr name);
  [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CreateProcess(string program, StringBuilder line, IntPtr process, IntPtr thread, bool inherit, int flags, IntPtr environment, string folder, ref Startup startup, out Started started);

  static IntPtr desktop;
  static string name;
  public static void Open(string desktopName) {
    name = desktopName;
    desktop = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero); // GENERIC_ALL
    if (desktop == IntPtr.Zero) throw new Win32Exception();
  }
  // PowerShell's own thread may hold a window, and then cannot move to another desktop.
  static T There<T>(Func<T> work) {
    T result = default(T);
    Exception failure = null;
    var thread = new Thread(() => {
      try {
        if (!SetThreadDesktop(desktop)) throw new Win32Exception();
        SetThreadDpiAwarenessContext(new IntPtr(-4)); // per monitor, so places are in pixels
        result = work();
      } catch (Exception e) { failure = e; }
    });
    thread.Start();
    thread.Join();
    if (failure != null) throw new Exception(failure.Message);
    return result;
  }
  // The program gets this process's environment, and arguments written as a command line has them.
  public static int Start(string program, string arguments, string folder) {
    var startup = new Startup { Size = Marshal.SizeOf(typeof(Startup)), Desktop = "winsta0\\" + name };
    Started started;
    if (!CreateProcess(program, new StringBuilder("\"" + program + "\" " + arguments), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, folder, ref startup, out started)) throw new Win32Exception();
    CloseHandle(started.Thread);
    CloseHandle(started.Process);
    return started.ProcessId;
  }
  // Whether a program holds the mutex of this name, which one that was ended no longer does.
  public static bool Held(string mutex) {
    Mutex found;
    if (!Mutex.TryOpenExisting(mutex, out found)) return false;
    using (found) {
      try { if (!found.WaitOne(0)) return true; } catch (AbandonedMutexException) { }
      found.ReleaseMutex();
      return false;
    }
  }
  // The names a program gave its threads.
  public static string[] Threads(int process) {
    var names = new List<string>();
    foreach (System.Diagnostics.ProcessThread thread in System.Diagnostics.Process.GetProcessById(process).Threads) {
      var handle = OpenThread(0x0800, false, thread.Id); // THREAD_QUERY_LIMITED_INFORMATION
      if (handle == IntPtr.Zero) continue;
      IntPtr name;
      if (GetThreadDescription(handle, out name) >= 0) {
        names.Add(Marshal.PtrToStringUni(name));
        LocalFree(name);
      }
      CloseHandle(handle);
    }
    return names.ToArray();
  }
  static Hashtable Describe(IntPtr window) {
    StringBuilder kind = new StringBuilder(256), title = new StringBuilder(256);
    GetClassName(window, kind, kind.Capacity);
    GetWindowText(window, title, title.Capacity);
    Box box;
    GetWindowRect(window, out box);
    return new Hashtable {
      { "window", window.ToInt64() }, { "class", kind.ToString() }, { "title", title.ToString() },
      { "visible", IsWindowVisible(window) }, { "minimized", IsIconic(window) },
      { "x", box.Left }, { "y", box.Top },
      { "width", box.Right - box.Left }, { "height", box.Bottom - box.Top }
    };
  }
  public static Hashtable[] Windows(int process) {
    return There(() => {
      var found = new List<Hashtable>();
      EnumDesktopWindows(desktop, (window, data) => {
        int owner;
        GetWindowThreadProcessId(window, out owner);
        if (owner == process) found.Add(Describe(window));
        return true;
      }, IntPtr.Zero);
      return found.ToArray();
    });
  }
  public static Hashtable[] Children(IntPtr parent) {
    return There(() => {
      var found = new List<Hashtable>();
      EnumChildWindows(parent, (window, data) => { found.Add(Describe(window)); return true; }, IntPtr.Zero);
      return found.ToArray();
    });
  }
  static IntPtr FocusOf(IntPtr window) {
    int process;
    var info = new GuiThread { Size = Marshal.SizeOf(typeof(GuiThread)) };
    GetGUIThreadInfo(GetWindowThreadProcessId(window, out process), ref info);
    return info.Focus;
  }
  // The window with the keyboard in the app's input queue, then the windows that hold it.
  public static Hashtable[] Focused(IntPtr window) {
    return There(() => {
      var chain = new List<Hashtable>();
      var root = GetDesktopWindow();
      for (var at = FocusOf(window); at != IntPtr.Zero && at != root; at = GetAncestor(at, 1)) chain.Add(Describe(at));
      return chain.ToArray();
    });
  }
  // What a click on it does; only the shown desktop has a window in front.
  public static bool Activate(IntPtr window) {
    return There(() => {
      int process;
      uint here = GetCurrentThreadId(), there = GetWindowThreadProcessId(window, out process);
      AttachThreadInput(here, there, true);
      SetActiveWindow(window);
      SetFocus(window);
      AttachThreadInput(here, there, false);
      return true;
    });
  }
  // Each character goes to whatever has the keyboard then, as Windows sends what is typed.
  public static bool Type(IntPtr window, string text, int every) {
    return There(() => {
      foreach (var character in text) {
        PostMessage(FocusOf(window), 0x0102, new IntPtr(character), new IntPtr(1)); // WM_CHAR
        Thread.Sleep(every);
      }
      return true;
    });
  }
  // Presses a key, by its virtual code, while others are held, as Ctrl is for a shortcut: the app's
  // own input queue is told they are down.
  public static bool Press(IntPtr window, int key, int[] held) {
    return There(() => {
      int process;
      uint here = GetCurrentThreadId(), there = GetWindowThreadProcessId(window, out process);
      AttachThreadInput(here, there, true);
      byte[] before = new byte[256], keys = new byte[256];
      GetKeyboardState(before);
      foreach (var code in held) keys[code] = 0x80;
      SetKeyboardState(keys);
      var focus = FocusOf(window);
      var scan = (int)MapVirtualKey((uint)key, 0) << 16;
      PostMessage(focus, 0x0100, new IntPtr(key), new IntPtr(scan | 1)); // WM_KEYDOWN
      Thread.Sleep(80);
      PostMessage(focus, 0x0101, new IntPtr(key), new IntPtr(scan | 1)); // WM_KEYUP
      Thread.Sleep(80);
      SetKeyboardState(before);
      AttachThreadInput(here, there, false);
      return true;
    });
  }
  public static bool Show(IntPtr window, int command) {
    return There(() => ShowWindowAsync(window, command));
  }
  // The windows inside one, the one in front first.
  public static Hashtable[] Stack(IntPtr parent) {
    return There(() => {
      var found = new List<Hashtable>();
      for (var at = GetWindow(parent, 5); at != IntPtr.Zero; at = GetWindow(at, 2)) found.Add(Describe(at)); // GW_CHILD, GW_HWNDNEXT
      return found.ToArray();
    });
  }
  // The window a click at a point of the screen reaches, then the windows that hold it.
  public static Hashtable[] Hit(int x, int y) {
    return There(() => {
      var chain = new List<Hashtable>();
      var root = GetDesktopWindow();
      for (var at = WindowFromPoint(new Spot { X = x, Y = y }); at != IntPtr.Zero && at != root; at = GetAncestor(at, 1)) chain.Add(Describe(at));
      return chain.ToArray();
    });
  }
  // The window at a point of the screen. Where it has to be one of a process it fails for any other: another
  // program may have opened something over that point.
  static IntPtr WindowAt(Spot spot, int process) {
    int owner;
    var at = WindowFromPoint(spot);
    GetWindowThreadProcessId(at, out owner);
    if (process == 0 || owner == process) return at;
    var found = Describe(at);
    throw new Exception("\"" + found["title"] + "\" (" + found["class"] + ") of process " + owner + " lies over the point.");
  }
  // A click of the left button at a point of the screen, sent to the window there as Windows
  // sends a click: what lies over the point takes it, or nothing does where that is not of the process.
  public static Hashtable Click(int x, int y, int process) {
    return There(() => {
      var at = WindowAt(new Spot { X = x, Y = y }, process);
      var spot = new Spot { X = x, Y = y };
      ScreenToClient(at, ref spot);
      var place = new IntPtr((spot.Y << 16) | (spot.X & 0xFFFF));
      PostMessage(at, 0x0200, IntPtr.Zero, place); // WM_MOUSEMOVE
      Thread.Sleep(100);
      // A window that draws its own caption says which of its buttons the pointer is on.
      var screen = new IntPtr((y << 16) | (x & 0xFFFF));
      var part = SendMessage(at, 0x0084, IntPtr.Zero, screen); // WM_NCHITTEST
      var told = Describe(at);
      told["part"] = part.ToInt64();
      if (part.ToInt64() > 1) { // HTCLIENT
        PostMessage(at, 0x00A0, part, screen); // WM_NCMOUSEMOVE
        PostMessage(at, 0x00A1, part, screen); // WM_NCLBUTTONDOWN
        Thread.Sleep(60);
        PostMessage(at, 0x00A2, part, screen); // WM_NCLBUTTONUP
        return told;
      }
      PostMessage(at, 0x0201, new IntPtr(1), place); // WM_LBUTTONDOWN, MK_LBUTTON
      Thread.Sleep(60);
      PostMessage(at, 0x0202, IntPtr.Zero, place); // WM_LBUTTONUP
      return told;
    });
  }
  // The window the left button was pressed in and is still down, which hears of the pointer until it is
  // let go of, wherever that goes, and where the pointer was last.
  static IntPtr held = IntPtr.Zero;
  static Spot pointer;
  static IntPtr Into(IntPtr window, int x, int y) {
    var spot = new Spot { X = x, Y = y };
    ScreenToClient(window, ref spot);
    return new IntPtr((spot.Y << 16) | (spot.X & 0xFFFF));
  }
  // Moves the pointer to a point of the screen in so many steps, with what was taken there.
  public static bool Move(int x, int y, int steps) {
    return There(() => {
      var from = pointer;
      for (var step = 1; step <= steps; step++) {
        pointer = new Spot { X = from.X + (x - from.X) * step / steps, Y = from.Y + (y - from.Y) * step / steps };
        var at = held != IntPtr.Zero ? held : WindowFromPoint(pointer);
        PostMessage(at, 0x0200, new IntPtr(held != IntPtr.Zero ? 1 : 0), Into(at, pointer.X, pointer.Y)); // WM_MOUSEMOVE, MK_LBUTTON
        Thread.Sleep(16);
      }
      return true;
    });
  }
  // Presses the left button at a point of the screen, where a window of the process lies, and keeps it down
  // until Drop.
  public static bool Take(int x, int y, int process) {
    Move(x, y, 1);
    return There(() => {
      Thread.Sleep(100);
      held = WindowAt(pointer, process);
      PostMessage(held, 0x0201, new IntPtr(1), Into(held, x, y)); // WM_LBUTTONDOWN, MK_LBUTTON
      return true;
    });
  }
  public static bool Drop() {
    return There(() => {
      if (held == IntPtr.Zero) return false;
      PostMessage(held, 0x0202, IntPtr.Zero, Into(held, pointer.X, pointer.Y)); // WM_LBUTTONUP
      held = IntPtr.Zero;
      return true;
    });
  }
  // What a window tells assistive technology, in the order it reads it: each part's role, name,
  // place on the screen and state, and how deep it lies.
  public static Hashtable[] Parts(IntPtr window) {
    return There(() => {
      var asked = new CacheRequest { TreeScope = TreeScope.Subtree, TreeFilter = Automation.RawViewCondition };
      foreach (var property in new[] {
        AutomationElement.NameProperty, AutomationElement.ControlTypeProperty, AutomationElement.BoundingRectangleProperty,
        AutomationElement.IsEnabledProperty, AutomationElement.HasKeyboardFocusProperty, AutomationElement.LocalizedControlTypeProperty,
        ValuePattern.ValueProperty, TogglePattern.ToggleStateProperty, SelectionItemPattern.IsSelectedProperty,
        ExpandCollapsePattern.ExpandCollapseStateProperty
      }) asked.Add(property);
      var found = new List<Hashtable>();
      Walk(AutomationElement.FromHandle(window).GetUpdatedCache(asked), 0, found);
      return found.ToArray();
    });
  }
  static void Walk(AutomationElement at, int depth, List<Hashtable> found) {
    var box = at.Cached.BoundingRectangle;
    var part = new Hashtable {
      { "role", at.Cached.ControlType.ProgrammaticName.Replace("ControlType.", "") }, { "name", at.Cached.Name },
      { "enabled", at.Cached.IsEnabled }, { "focused", at.Cached.HasKeyboardFocus }, { "depth", depth }
    };
    if (!box.IsEmpty) {
      part["x"] = (int)box.X; part["y"] = (int)box.Y; part["width"] = (int)box.Width; part["height"] = (int)box.Height;
    }
    Tell(at, part, "value", ValuePattern.ValueProperty);
    Tell(at, part, "toggled", TogglePattern.ToggleStateProperty);
    Tell(at, part, "selected", SelectionItemPattern.IsSelectedProperty);
    Tell(at, part, "expanded", ExpandCollapsePattern.ExpandCollapseStateProperty);
    found.Add(part);
    foreach (AutomationElement child in at.CachedChildren) Walk(child, depth + 1, found);
  }
  static void Tell(AutomationElement at, Hashtable part, string name, AutomationProperty property) {
    var value = at.GetCachedPropertyValue(property, true);
    if (value != null && value != AutomationElement.NotSupported) part[name] = value is bool ? value : value.ToString();
  }
  // Turns the wheel over a point of the screen by so many notches, down where they are negative.
  public static bool Wheel(int x, int y, int notches) {
    return There(() => {
      var at = WindowFromPoint(new Spot { X = x, Y = y });
      var screen = new IntPtr((y << 16) | (x & 0xFFFF));
      for (var turn = 0; turn < Math.Abs(notches); turn++) {
        PostMessage(at, 0x020A, new IntPtr(Math.Sign(notches) * 120 << 16), screen); // WM_MOUSEWHEEL
        Thread.Sleep(30);
      }
      return true;
    });
  }
  // Moves and sizes a window without activating it.
  public static bool Place(IntPtr window, int x, int y, int width, int height) {
    return There(() => SetWindowPos(window, IntPtr.Zero, x, y, width, height, 0x0014)); // SWP_NOZORDER | SWP_NOACTIVATE
  }
  // What a window shows, for as long as `use` has it.
  static T Shown<T>(IntPtr window, Func<Bitmap, Box, bool, T> use) {
    Box box;
    GetWindowRect(window, out box);
    using (var picture = new Bitmap(box.Right - box.Left, box.Bottom - box.Top))
    using (var canvas = Graphics.FromImage(picture)) {
      // What is of this very color GDI+ takes for a place nothing drew on, and leaves what was there
      // before: the edges of dimmed letters came out as holes.
      canvas.Clear(Color.FromArgb(0x0D, 0x0B, 0x0C));
      var target = canvas.GetHdc();
      var drawn = PrintWindow(window, target, 2); // PW_RENDERFULLCONTENT
      canvas.ReleaseHdc(target);
      return use(picture, box, drawn);
    }
  }
  public static bool Picture(IntPtr window, string path) {
    return There(() => Shown(window, (picture, box, drawn) => {
      picture.Save(path);
      return drawn;
    }));
  }
  // The colors a window shows at points of the screen, each its x and its y after one another.
  public static string[] Colors(IntPtr window, int[] points) {
    return There(() => Shown(window, (picture, box, drawn) => {
      var found = new string[points.Length / 2];
      for (var at = 0; at < found.Length; at++) {
        var color = picture.GetPixel(points[2 * at] - box.Left, points[2 * at + 1] - box.Top);
        found[at] = color.R.ToString("x2") + color.G.ToString("x2") + color.B.ToString("x2");
      }
      return found;
    }));
  }
}
'@
[HiddenDesktop]::Open($Desktop)
while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $request = $line | ConvertFrom-Json
    $window = [IntPtr][long]$request.window
    $result = switch ($request.action) {
      'start' { [HiddenDesktop]::Start($request.program, $request.arguments, $request.folder) }
      'held' { [HiddenDesktop]::Held($request.mutex) }
      'threads' { , @([HiddenDesktop]::Threads($request.process)) }
      'windows' { , @([HiddenDesktop]::Windows($request.process)) }
      'children' { , @([HiddenDesktop]::Children($window)) }
      'focused' { , @([HiddenDesktop]::Focused($window)) }
      'activate' { [HiddenDesktop]::Activate($window) }
      'type' { [HiddenDesktop]::Type($window, $request.text, $request.every) }
      'press' { [HiddenDesktop]::Press($window, $request.key, [int[]]@($request.held)) }
      'show' { [HiddenDesktop]::Show($window, $request.command) }
      'picture' { [HiddenDesktop]::Picture($window, $request.path) }
      'colors' { , @([HiddenDesktop]::Colors($window, [int[]]@($request.points))) }
      'stack' { , @([HiddenDesktop]::Stack($window)) }
      'hit' { , @([HiddenDesktop]::Hit($request.x, $request.y)) }
      'click' { [HiddenDesktop]::Click($request.x, $request.y, [int]$request.process) }
      'move' { [HiddenDesktop]::Move($request.x, $request.y, $request.steps) }
      'take' { [HiddenDesktop]::Take($request.x, $request.y, $request.process) }
      'drop' { [HiddenDesktop]::Drop() }
      'wheel' { [HiddenDesktop]::Wheel($request.x, $request.y, $request.notches) }
      'parts' { , @([HiddenDesktop]::Parts($window)) }
      'place' { [HiddenDesktop]::Place($window, $request.x, $request.y, $request.width, $request.height) }
      default { throw "Unknown request $($request.action)" }
    }
    $answer = @{ result = $result }
  } catch {
    $answer = @{ error = $_.Exception.Message }
  }
  [Console]::Out.WriteLine((ConvertTo-Json $answer -Compress -Depth 4))
}
