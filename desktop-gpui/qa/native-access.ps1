# Run only against the synthetic GPUI window on the caller's hidden desktop.
# Do not touch the physical cursor, foreground window or system clipboard.
param(
    [Parameter(Mandatory)][int]$Parent,
    [Parameter(Mandatory)][int]$Application,
    [Parameter(Mandatory)][long]$Window
)
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = [Console]::InputEncoding
$request = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
$assemblies = @(
    'System.dll'
    'System.Core.dll'
    [System.Windows.Automation.AutomationElement].Assembly.Location
    [System.Windows.Automation.AutomationPattern].Assembly.Location
    [System.Windows.Rect].Assembly.Location
)
Add-Type -ReferencedAssemblies $assemblies -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Automation;

public static class NativeAccess {
    delegate bool EnumWindowsProc(IntPtr window, IntPtr arg);
    [StructLayout(LayoutKind.Sequential)] struct Point { public int x; public int y; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr OpenDesktop(string name,int flags,bool inherit,uint access);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll")] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,EnumWindowsProc callback,IntPtr arg);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window,StringBuilder name,int size);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window,ref Point point);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window,int id,IntPtr wp,IntPtr lp,int flags,int ms,out IntPtr result);

    public sealed class Control {
        public string name, role;
        public bool focusable, focused, visible, enabled, invoke, expandable, expanded;
        public double x,y,width,height;
    }
    public sealed class Report {
        public List<Control> controls = new List<Control>();
        public List<int> hits = new List<int>();
        public int count;
    }

    static int At(IntPtr window,int message, Point point) {
        if (point.x < -32768 || point.x > 32767 || point.y < -32768 || point.y > 32767)
            throw new InvalidOperationException("Point is outside a window message.");
        var lparam = new IntPtr((point.x & 65535) | (point.y << 16));
        IntPtr result;
        if (SendMessageTimeout(window,message,IntPtr.Zero,lparam,2,3000,out result)==IntPtr.Zero)
            throw new InvalidOperationException("No answer from the hidden GPUI window.");
        return result.ToInt32();
    }

    static void Probe(IntPtr window, Report report, int[] points) {
        if (points.Length%2!=0) throw new ArgumentException("Incomplete position.");
        for(int i=0;i<points.Length;i+=2) {
            var point = new Point {x=points[i],y=points[i+1]};
            // GPUI checks its current mouse hitboxes inside WM_NCHITTEST.
            // Feed its hidden HWND a client move, then the screen hit test.
            At(window,0x0200,point);
            if(!ClientToScreen(window,ref point)) throw new InvalidOperationException("ClientToScreen failed.");
            report.hits.Add(At(window,0x0084,point));
        }
    }

    static void Inspect(IntPtr window,int application, Report report,string[] labels,string action,string target) {
        var root = AutomationElement.FromHandle(window);
        if(root==null || root.Current.ProcessId!=application)
            throw new InvalidOperationException("Unexpected UI Automation owner.");
        var allowed = new HashSet<string>(labels,StringComparer.Ordinal);
        AutomationElement found = null;
        // AccessKit may return a provisional window while GPUI constructs
        // the first semantic tree. Query only this HWND's descendants.
        AutomationElementCollection nodes = null;
        for(int attempt=0;attempt<100;attempt++) {
            nodes=root.FindAll(TreeScope.Descendants,Condition.TrueCondition);
            if(nodes.Count>0)break;
            Thread.Sleep(50);
        }
        report.count=nodes.Count;
        foreach(AutomationElement node in nodes) {
            var c=node.Current;
            var name=c.Name;
            // No text, value or password patterns. Emit only known labels,
            // state bits, control types and geometry from the fixture.
            if(!allowed.Contains(name))continue;
            object invoker, disclosure;
            var rectangle=c.BoundingRectangle;
            bool invoke=node.TryGetCurrentPattern(InvokePattern.Pattern,out invoker);
            bool expandable=node.TryGetCurrentPattern(ExpandCollapsePattern.Pattern,out disclosure);
            bool expanded=expandable && ((ExpandCollapsePattern)disclosure).Current.ExpandCollapseState==
                ExpandCollapseState.Expanded;
            report.controls.Add(new Control {
                name=name, role=c.ControlType.ProgrammaticName,
                focusable=c.IsKeyboardFocusable, focused=c.HasKeyboardFocus,
                visible=!c.IsOffscreen && !rectangle.IsEmpty,
                enabled=c.IsEnabled, invoke=invoke, expandable=expandable, expanded=expanded,
                x=rectangle.IsEmpty?0:rectangle.X,y=rectangle.IsEmpty?0:rectangle.Y,
                width=rectangle.IsEmpty?0:rectangle.Width,height=rectangle.IsEmpty?0:rectangle.Height,
            });
            if(action!="read" && name==target && (c.ControlType==ControlType.Button ||
                    action=="focus" && c.ControlType==ControlType.TabItem ||
                    (action=="expand" || action=="collapse") && c.ControlType==ControlType.ComboBox)) {
                if(found!=null || !c.IsEnabled || c.IsOffscreen || rectangle.IsEmpty)
                    throw new InvalidOperationException("Ambiguous or unavailable action.");
                found=node;
            }
        }
        if(action=="read")return;
        if(found==null)throw new InvalidOperationException("Missing action.");
        if(action=="focus")found.SetFocus();
        else if(action=="invoke")((InvokePattern)found.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
        else if(action=="expand" || action=="collapse") {
            var pattern=(ExpandCollapsePattern)found.GetCurrentPattern(ExpandCollapsePattern.Pattern);
            if(action=="expand")pattern.Expand();
            else pattern.Collapse();
        }
        else throw new ArgumentException("Unknown action.");
    }

    public static Report Run(int parent,int application,IntPtr window,string[] labels,string action,string target,int[] points) {
        var desk=OpenDesktop("agent-studio-qa-"+parent,0,false,0xC1);
        if(desk==IntPtr.Zero)throw new InvalidOperationException("Missing QA desktop.");
        var report=new Report();
        Exception failure=null;
        var worker=new Thread(delegate(){
            try {
                if(!SetThreadDesktop(desk))throw new InvalidOperationException("Cannot enter QA desktop.");
                SetThreadDpiAwarenessContext((IntPtr)(-4));
                bool found=false;
                EnumDesktopWindows(desk,delegate(IntPtr candidate,IntPtr arg){if(candidate==window)found=true;return true;},IntPtr.Zero);
                int id;
                var title=new StringBuilder(96);
                if(!found || GetWindowThreadProcessId(window,out id)==0 || id!=application ||
                   !IsWindowVisible(window) || GetWindowText(window,title,96)==0 || title.ToString()!="[GPUI workspace]")
                    throw new InvalidOperationException("Not a GPUI test window.");
                if(action=="activate") {
                    // The hidden input queue is not the physical foreground
                    // desktop. Give AccessKit its normal activation message,
                    // without setting a foreground window or moving focus.
                    IntPtr reply;
                    if(SendMessageTimeout(window,0x0006,(IntPtr)1,IntPtr.Zero,2,3000,out reply)==IntPtr.Zero)
                        throw new InvalidOperationException("No hidden activation reply.");
                    return;
                }
                if(points!=null && points.Length>0)Probe(window,report,points);
                if(labels!=null && labels.Length>0)Inspect(window,application,report,labels,action,target);
            } catch(Exception error) { failure=error; }
        });
        try {
            worker.SetApartmentState(ApartmentState.MTA);
            worker.Start();
            worker.Join();
            if(failure!=null)throw failure;
            return report;
        } finally { CloseDesktop(desk); }
    }
}
"@
$result = [NativeAccess]::Run($Parent,$Application,[IntPtr]$Window,
    [string[]]$request.labels, [string]$request.action,
    [string]$request.target, [int[]]$request.points)
ConvertTo-Json -Compress -Depth 5 -InputObject $result
