# Only the test process's own Windows file dialog, on the named hidden desktop.
# WindowFromPoint stops at the DirectUI container for a common dialog when
# running off-screen. Send the edit and button notifications to the child HWNDs.
param(
  [Parameter(Mandatory)][int]$Parent,
  [Parameter(Mandatory)][int]$Application,
  [Parameter(Mandatory)][long]$Dialog,
  [Parameter(Mandatory)][long]$Field,
  [Parameter(Mandatory)][long]$Button,
  [Parameter(Mandatory)][string]$File
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\artifacts\gpui'))
$full = [IO.Path]::GetFullPath($File)
$dir = [IO.Path]::GetDirectoryName($full)
if ([IO.Path]::GetDirectoryName($dir) -ne $root -or [IO.Path]::GetFileName($dir) -notmatch '^product-[a-z0-9]+$' -or [IO.Path]::GetFileName($full) -ne 'test-192.png' -or -not [IO.File]::Exists($full)) { throw 'Not a staged image.' }
Add-Type @'
using System;
using System.Threading;
using System.Runtime.InteropServices;
using System.Text;
public static class OwnPicker {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr OpenDesktop(string name,uint flags,bool inherit,uint access);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern bool SetThreadDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent,IntPtr child);
  [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,EnumProc each,IntPtr data);
  delegate bool EnumProc(IntPtr window, IntPtr param);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window,StringBuilder name,int size);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window,int id,IntPtr wparam,StringBuilder arg,int flags,int ms,out IntPtr result);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr window,int id,IntPtr wparam,IntPtr lparam);
  static void Check(IntPtr h,string expect,int owner) {
    int pid;
    StringBuilder name=new StringBuilder(256);
    GetClassName(h,name,name.Capacity);
    if(GetWindowThreadProcessId(h,out pid)==0||pid!=owner||!IsWindowVisible(h)||name.ToString()!=expect) throw new Exception("Unrecognized control.");
  }
  public static void Choose(int parent,int app,IntPtr dialog,IntPtr edit,IntPtr button,string file){
    IntPtr desktop=OpenDesktop("agent-studio-qa-"+parent,0,false,0xC1);
    if(desktop==IntPtr.Zero) throw new Exception("Isolated desktop missing.");
    Exception failure=null;
    var t=new Thread(delegate(){
      try {
        if(!SetThreadDesktop(desktop))throw new Exception("Isolated desktop unavailable.");
        bool found=false;
        EnumDesktopWindows(desktop,(window,param)=>{if(window==dialog)found=true;return true;},IntPtr.Zero);
        if(!found||!IsChild(dialog,edit)||!IsChild(dialog,button))throw new Exception("Wrong dialog.");
        Check(dialog,"#32770",app);
        Check(edit,"Edit",app);
        Check(button,"Button",app);
        IntPtr result;
        if(SendMessageTimeout(edit,12,IntPtr.Zero,new StringBuilder(file),2,4000,out result)==IntPtr.Zero || result==IntPtr.Zero)
          throw new Exception("File input not set.");
        StringBuilder check=new StringBuilder(file.Length+2);
        if(SendMessageTimeout(edit,13,new IntPtr(check.Capacity),check,2,4000,out result)==IntPtr.Zero||check.ToString()!=file)
          throw new Exception("Staged path did not match.");
        if(!PostMessage(button,0xF5,IntPtr.Zero,IntPtr.Zero))throw new Exception("Could not open staged file.");
      }catch(Exception e){failure=e;}
    });
    t.Start();
    t.Join();
    CloseDesktop(desktop);
    if(failure!=null)throw failure;
  }
}
'@
[OwnPicker]::Choose($Parent,$Application,[IntPtr]$Dialog,[IntPtr]$Field,[IntPtr]$Button,$full)
