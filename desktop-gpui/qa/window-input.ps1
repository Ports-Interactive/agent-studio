# A Windows message to a specific GPUI fixture on its hidden desktop.
# Never inject physical input or attach to any foreground desktop.
param(
  [Parameter(Mandatory)][int]$Parent,
  [Parameter(Mandatory)][int]$Application,
  [Parameter(Mandatory)][long]$Window,
  [Parameter(Mandatory)][ValidateSet('close','hover','wheel','fullscreen','reload','zoomin','zoomout','zoomreset','right','left','end','home','ctrlend','ctrlhome','escape','enter','ctrlenter','space','down','up','tab','backtab','new','search','navsearch','backspace','comma','selectall','altup','altdown','menu','drag','draghold','dragx','dragxhold','release','shiftleft','shiftright')][string]$Action,
  [int]$X=0,[int]$Y=0,[int]$Delta=0
)
$ErrorActionPreference='Stop'
Add-Type @'
using System;
using System.Threading;
using System.Runtime.InteropServices;
using System.Text;
public static class FixtureInput {
  [StructLayout(LayoutKind.Sequential)] struct Point {public int x,y;}
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window,ref Point pt);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr OpenDesktop(string name,uint flags,bool inherit,uint access);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern bool SetThreadDesktop(IntPtr desktop);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr window,int message,IntPtr wp,IntPtr lp);
  [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,EnumProc each,IntPtr data);
  delegate bool EnumProc(IntPtr window,IntPtr param);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window,StringBuilder name,int size);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window,int id,IntPtr wparam,IntPtr arg,int flags,int ms,out IntPtr result);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint idAttach,uint idAttachTo,bool attach);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern bool GetKeyboardState([Out] byte[] keys);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint key,uint type);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  static void Send(IntPtr h,int msg,int wp,int lp){
    IntPtr result;
    if(SendMessageTimeout(h,msg,(IntPtr)wp,(IntPtr)lp,2,3000,out result)==IntPtr.Zero) throw new Exception("No answer from GPUI.");
  }
  public static void Input(int parent,int application,IntPtr window,int x,int y,int delta,int key,bool ctrl,bool alt,bool shift) {
    IntPtr desktop=OpenDesktop("agent-studio-qa-"+parent,0,false,0xC1);
    if(desktop==IntPtr.Zero)throw new Exception("Missing QA desktop.");
    Exception failure=null;
    Thread t=new Thread(delegate(){
      try{
        if(!SetThreadDesktop(desktop))throw new Exception("No QA desktop.");
        bool found=false;
        EnumDesktopWindows(desktop,delegate(IntPtr candidate,IntPtr arg){if(candidate==window)found=true;return true;},IntPtr.Zero);
        int pid;
        uint id=GetWindowThreadProcessId(window,out pid);
        StringBuilder title=new StringBuilder(128);
        if(!found||id==0||pid!=application||!IsWindowVisible(window)||GetWindowText(window,title,128)==0||title.ToString()!="[GPUI workspace]") throw new Exception("Not a GPUI test window.");
        if(key==-7){
          if(!PostMessage(window,0x10,IntPtr.Zero,IntPtr.Zero))throw new Exception("Could not queue Close.");
          return;
        }
        if(key==-1||key==-3||key==-4||key==-5||key==-6){
          SetThreadDpiAwarenessContext((IntPtr)(-4));
          Point pt=new Point{x=x,y=y};
          if(!ScreenToClient(window,ref pt))throw new Exception("No drag target.");
          bool vertical=key==-1||key==-6;
          int dx=vertical?0:delta,dy=vertical?delta:0;
          int start=(pt.x&65535)|(pt.y<<16);
          if(key==-5){Send(window,0x202,0,start);return;}
          Send(window,0x200,0,start);
          Thread.Sleep(75);
          Send(window,0x201,1,start);
          for(int i=1;i<=12;i++){
            Thread.Sleep(20);
            Send(window,0x200,1,((pt.x+dx*i/12)&65535)|((pt.y+dy*i/12)<<16));
          }
          if(key==-4||key==-6)return;
          Thread.Sleep(40);
          Send(window,0x202,0,((pt.x+dx)&65535)|((pt.y+dy)<<16));
          return;
        }
        if(key==0 || key==-2){
          SetThreadDpiAwarenessContext((IntPtr)(-4));
          Point pt=new Point{x=x,y=y};
          if(!ScreenToClient(window,ref pt))throw new Exception("No client target.");
          Send(window,0x200,0,(pt.x&65535)|(pt.y<<16));
          Thread.Sleep(100);
          if(key==-2)return;
          if(!PostMessage(window,0x20A,(IntPtr)(delta<<16),(IntPtr)((x&65535)|(y<<16))))throw new Exception("Could not send the mouse wheel.");
          return;
        }
        uint me=GetCurrentThreadId();
        if(!AttachThreadInput(me,id,true))throw new Exception("Could not reach test input queue.");
        byte[] saved = new byte[256];
        try{
          if(!GetKeyboardState(saved))throw new Exception("Keyboard unavailable.");
          byte[] state=new byte[256];
          if(ctrl){state[0x11]=0x80;state[0xA2]=0x80;}
          if(alt){state[0x12]=0x80;state[0xA4]=0x80;}
          if(shift){state[0x10]=0x80;state[0xA0]=0x80;}
          state[key]=0x80;
          if(!SetKeyboardState(state))throw new Exception("No keyboard state.");
          int flags = 1 | ((int)MapVirtualKey((uint)key,0)<<16);
          // GPUI intercepts WM_KEYDOWN in its message pump before DispatchMessage.
          if(!PostMessage(window,0x100,(IntPtr)key,(IntPtr)flags))throw new Exception("Could not queue key.");
          Thread.Sleep(170);
          state[key]=0;
          SetKeyboardState(state);
          if(!PostMessage(window,0x101,(IntPtr)key,(IntPtr)(flags|unchecked((int)0xC0000000)))) throw new Exception("Could not release key.");
          Thread.Sleep(65);
        }finally{
          SetKeyboardState(saved);
          AttachThreadInput(me,id,false);
        }
      }catch(Exception e){failure=e;}
    });
    t.Start();t.Join();CloseDesktop(desktop);
    if(failure!=null)throw failure;
  }
}
'@
$keys=@{close=-7;hover=-2;wheel=0;fullscreen=122;reload=82;zoomin=187;zoomout=189;zoomreset=48;right=39;left=37;end=35;home=36;ctrlend=35;ctrlhome=36;escape=27;enter=13;ctrlenter=13;space=32;down=40;up=38;tab=9;backtab=9;new=78;search=70;navsearch=75;backspace=8;comma=188;selectall=65;altup=38;altdown=40;menu=121;drag=-1;draghold=-6;dragx=-3;dragxhold=-4;release=-5;shiftleft=37;shiftright=39}
[FixtureInput]::Input($Parent,$Application,[IntPtr]$Window,$X,$Y,$Delta,$keys[$Action],$Action -in @('reload','zoomin','zoomout','zoomreset','new','search','navsearch','comma','selectall','ctrlend','ctrlhome','ctrlenter'),$Action -in @('altup','altdown'),$Action -in @('menu','backtab','shiftleft','shiftright'))
