# Ctrl+ and Ctrl+0 for the staged Tauri fixture only. No input desktop,
# pointer movement, global modifier state, SendInput or clipboard APIs.
param(
  [Parameter(Mandatory)][int]$Parent,
  [Parameter(Mandatory)][int]$Application,
  [Parameter(Mandatory)][long]$Window,
  [Parameter(Mandatory)][long]$Focus,
  [Parameter(Mandatory)][ValidateSet('larger','smaller','reset')][string]$Action
)
$ErrorActionPreference='Stop'
Add-Type @'
using System;
using System.Threading;
using System.Runtime.InteropServices;
using System.Text;
public static class FixtureZoom {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr OpenDesktop(string name,uint flags,bool inherit,uint access);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern bool SetThreadDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr window,int message,IntPtr wp,IntPtr lp);
  [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,EnumProc each,IntPtr data);
  delegate bool EnumProc(IntPtr window,IntPtr param);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window,StringBuilder name,int size);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint idAttach,uint idAttachTo,bool attach);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern bool GetKeyboardState([Out] byte[] keys);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint key,uint type);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window,uint which);
  public static void Key(int parent,int application,IntPtr window,IntPtr focus,int key) {
    IntPtr desktop=OpenDesktop("agent-studio-qa-"+parent,0,false,0xC1);
    if(desktop==IntPtr.Zero)throw new Exception("Missing QA desktop.");
    Exception failure=null;
    Thread t=new Thread(delegate(){
      try{
        if(!SetThreadDesktop(desktop))throw new Exception("No QA desktop.");
        bool found=false;
        EnumDesktopWindows(desktop,delegate(IntPtr candidate,IntPtr arg){if(candidate==window)found=true;return true;},IntPtr.Zero);
        int pid;
        uint rootId=GetWindowThreadProcessId(window,out pid);
        StringBuilder title=new StringBuilder(128);
        if(!found || rootId==0 || pid!=application || !IsWindowVisible(window) ||
           GetWindowText(window,title,128)==0 || title.ToString()!="Agent Studio Desktop QA")
          throw new Exception("Not an isolated Tauri window.");
        uint thread=GetWindowThreadProcessId(focus,out pid);
        if(thread==0 || GetAncestor(focus,2)!=window || !IsWindowVisible(focus))
          throw new Exception("No focused child of the reference.");
        uint me=GetCurrentThreadId();
        if(!AttachThreadInput(me,thread,true))throw new Exception("No test input queue.");
        try{
          byte[] saved=new byte[256];
          if(!GetKeyboardState(saved))throw new Exception("No queue keyboard state.");
          try{
            byte[] state=new byte[256];
            state[0x11]=0x80;
            state[0xA2]=0x80;
            state[key]=0x80;
            if(!SetKeyboardState(state))throw new Exception("Cannot set queue state.");
            int flags=1|((int)MapVirtualKey((uint)key,0)<<16);
            if(!PostMessage(focus,0x100,(IntPtr)key,(IntPtr)flags))throw new Exception("Cannot queue key.");
            Thread.Sleep(170);
            state[key]=0;
            if(!SetKeyboardState(state))throw new Exception("Cannot release modifier.");
            if(!PostMessage(focus,0x101,(IntPtr)key,(IntPtr)(flags|unchecked((int)0xC0000000))))throw new Exception("Cannot release key.");
            Thread.Sleep(80);
          }finally{
            SetKeyboardState(saved);
          }
        }finally{
          AttachThreadInput(me,thread,false);
        }
      }catch(Exception e){failure=e;}
    });
    t.Start();t.Join();CloseDesktop(desktop);
    if(failure!=null)throw failure;
  }
}
'@
$keys=@{larger=187;smaller=189;reset=48}
[FixtureZoom]::Key($Parent,$Application,[IntPtr]$Window,[IntPtr]$Focus,$keys[$Action])
