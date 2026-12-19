// Windows-only test controller. The parent supplies only a private desktop,
// its own child PID and a verified target on that same window. No SendInput,
// desktop screenshots, production window enumeration or foreground changes.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Threading;

namespace StudioSample {
    public static class Present {
        [StructLayout(LayoutKind.Sequential)] struct Box {public int left,top,right,bottom;}
        [StructLayout(LayoutKind.Sequential)] struct Point {public int x,y;}
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr OpenDesktop(string name,uint flags,bool inherit,uint access);
        [DllImport("user32.dll")] static extern bool SetThreadDesktop(IntPtr desktop);
        [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out int pid);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr root,out Box box);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr root);
        [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent,IntPtr child);
        [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,Visit fn,IntPtr data);
        [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr root,IntPtr dc,uint flags);
        [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window,ref Point point);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr h,uint code,IntPtr w,IntPtr l);
        delegate bool Visit(IntPtr handle,IntPtr data);

        static void Send(IntPtr target,uint code,int w,int l){
            if(!PostMessage(target,code,new IntPtr(w),new IntPtr(l)))throw new Exception("Private input failed");
        }
        static byte[] Capture(Bitmap bitmap,IntPtr root,Rectangle region) {
            using(var g=Graphics.FromImage(bitmap)){
                var dc=g.GetHdc();
                try{if(!PrintWindow(root,dc,2))throw new Exception("No private surface");}
                finally{g.ReleaseHdc(dc);}
            }
            var pixels=bitmap.LockBits(region,ImageLockMode.ReadOnly,PixelFormat.Format32bppRgb);
            try{
                var green=new byte[region.Width*region.Height];
                var line=new byte[region.Width*4];
                for(int i=0;i<region.Height;i++){
                    Marshal.Copy(IntPtr.Add(pixels.Scan0,i*pixels.Stride),line,0,line.Length);
                    for(int j=0;j<region.Width;j++)green[i*region.Width+j]=line[4*j+1];
                }
                return green;
            }finally{bitmap.UnlockBits(pixels);}
        }
        static int Difference(byte[] a,byte[] b,bool typing) {
            int changed=0;
            for(int i=0;i<a.Length;i++){
                if(typing?(b[i]>175&&a[i]<160):Math.Abs(a[i]-b[i])>50)changed++;
            }
            return changed;
        }

        // Count visible changes independently of the application's UI state.
        // Timings include synchronous PrintWindow observation cost. They are
        // upper bounds, not display refresh or hardware latency readings.
        public static object Run(string mode,int parent,int process,long rootId,long targetId,int x,int y,int dpi,bool measure){
            var root=new IntPtr(rootId);
            var target=new IntPtr(targetId);
            var desktop=OpenDesktop("agent-studio-qa-"+parent,0,false,0xC1);
            if(desktop==IntPtr.Zero)throw new Exception("Missing private desktop");
            Exception error=null;
            object result=null;
            try{
                var thread=new Thread(()=>{
                    try{
                        if(!SetThreadDesktop(desktop))throw new Exception("Cannot enter test desktop");
                        SetThreadDpiAwarenessContext(new IntPtr(-4));
                        bool found=false;
                        Visit verify=(h,arg)=>{
                            int pid;
                            if(h==root&&GetWindowThreadProcessId(h,out pid)!=0&&pid==process&&IsWindowVisible(h))found=true;
                            return true;
                        };
                        EnumDesktopWindows(desktop,verify,IntPtr.Zero);
                        Box box;
                        if(!found||!GetWindowRect(root,out box)||(root!=target&&!IsChild(root,target)))
                            throw new Exception("Not a window on the specified private desktop");
                        using(var image=new Bitmap(box.right-box.left,box.bottom-box.top,PixelFormat.Format32bppRgb)){
                            bool typing=mode=="type";
                            int scale=dpi;
                            var region=new Rectangle(image.Width/2+(typing?-286:-240)*scale/100,
                                (typing?559:180)*scale/100,(typing?190:660)*scale/100,(typing?72:275)*scale/100);
                            var first=Capture(image,root,region);
                            var last=first;
                            var cost=new List<double>();
                            var changes=new List<double>();
                            var sent=new List<double>();
                            var watch=new Stopwatch();
                            Func<byte[]> frame=()=>{
                                double from=watch.Elapsed.TotalMilliseconds;
                                var next=Capture(image,root,region);
                                if(measure)cost.Add(watch.Elapsed.TotalMilliseconds-from);
                                return next;
                            };
                            if(typing){
                                foreach(var part in new[]{"sam","ple"}){
                                    var start=last;
                                    watch.Restart();
                                    foreach(char ch in part)Send(target,0x102,ch,1);
                                    do{
                                        last=frame();
                                        if(Difference(start,last,true)>34*scale*scale/10000)break;
                                        if(watch.ElapsedMilliseconds>12000)throw new Exception("Draft not visible");
                                        Thread.Sleep(2);
                                    }while(true);
                                    if(measure)changes.Add(watch.Elapsed.TotalMilliseconds);
                                    Thread.Sleep(140);
                                    last=Capture(image,root,region);
                                }
                            }else{
                                Point point=new Point{x=x,y=y};
                                if(!ScreenToClient(target,ref point))throw new Exception("No private wheel target");
                                Send(target,0x200,0,(point.x&65535)|(point.y<<16));
                                Thread.Sleep(150);
                                int delivered=0;
                                watch.Restart();
                                while(delivered<24||watch.ElapsedMilliseconds<1210){
                                    if(delivered<24&&watch.ElapsedMilliseconds>=delivered*35) {
                                        Send(target,0x20A,120<<16,(x&65535)|(y<<16));
                                        if(measure)sent.Add(watch.Elapsed.TotalMilliseconds);
                                        delivered++;
                                    }
                                    byte[] next=frame();
                                    double now=watch.Elapsed.TotalMilliseconds;
                                    if(Difference(last,next,false)>700) {
                                        if(measure)changes.Add(now);
                                        last=next;
                                    }
                                    Thread.Sleep(2);
                                }
                                Thread.Sleep(350);
                                last=Capture(image,root,region);
                            }
                            result=new {pixels=Difference(first,last,typing),changesMs=changes,captureMs=cost,wheelMs=sent};
                        }
                    }catch(Exception e){error=e;}
                });
                thread.Start();
                thread.Join();
                if(error!=null)throw error;
                return result;
            }finally{CloseDesktop(desktop);}
        }
    }
}
