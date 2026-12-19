# Load outside the measured interval. Input names only root PIDs we started.
# No process command lines, paths, arguments, window text or secrets.
param([switch]$Check,[switch]$Measure)
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;

namespace StudioSample {
    public class Tree : IDisposable {
        [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
        struct Entry {
            internal uint size,usage;
            internal int pid;
            internal IntPtr heap;
            internal uint module,threads;
            internal int parent,priority;
            internal uint flags;
            [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)]
            internal string unused;
        }
        [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint mask,uint pid);
        [DllImport("kernel32.dll")] static extern bool Process32FirstW(IntPtr snapshot,ref Entry item);
        [DllImport("kernel32.dll")] static extern bool Process32NextW(IntPtr snapshot,ref Entry item);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll",SetLastError=true)] static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
        [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr handle,out long start,out long end,out long kernel,out long user);

        // GPU Engine is a series of pid_x_luid_a_b_phys_i_eng_k_engtype_type
        // counters. Add only the selected processes on the same engine.
        [StructLayout(LayoutKind.Sequential)] struct Value {internal uint status; internal double ratio;}
        [StructLayout(LayoutKind.Sequential)] struct Item {internal IntPtr name; internal Value load;}
        [DllImport("pdh.dll",CharSet=CharSet.Unicode)] static extern uint PdhOpenQueryW(string src,IntPtr user,out IntPtr query);
        [DllImport("pdh.dll",CharSet=CharSet.Unicode)] static extern uint PdhAddEnglishCounterW(IntPtr q,string key,IntPtr user,out IntPtr counter);
        [DllImport("pdh.dll")] static extern uint PdhCollectQueryData(IntPtr q);
        [DllImport("pdh.dll")] static extern uint PdhCloseQuery(IntPtr q);
        [DllImport("pdh.dll")] static extern uint PdhGetFormattedCounterArrayW(IntPtr c,uint format,ref int bytes,out int count,IntPtr data);

        public static void CheckLayout(){
            if(IntPtr.Size!=8 || Marshal.SizeOf(typeof(Item))!=24 || Marshal.SizeOf(typeof(Entry))!=568)
                throw new Exception("Expected an x64 Windows test controller");
        }

        IntPtr query,counter;
        readonly int root;
        readonly Dictionary<int,IntPtr> handles=new Dictionary<int,IntPtr>();
        readonly Dictionary<int,Process> members=new Dictionary<int,Process>();
        readonly Dictionary<int,long> start=new Dictionary<int,long>();
        readonly Stopwatch elapsed=new Stopwatch();

        public Tree(int rootPid) {
            root=rootPid;
            if(PdhOpenQueryW(null,IntPtr.Zero,out query)==0
                && PdhAddEnglishCounterW(query,@"\GPU Engine(*)\Utilization Percentage",IntPtr.Zero,out counter)==0){
                PdhCollectQueryData(query);
            }
            Refresh();
            foreach(var p in members.Values)start.Add(p.Id,Used(p));
            elapsed.Start();
        }
        long Used(Process p){
            long birth,exit,kernel,user;
            if(!GetProcessTimes(handles[p.Id],out birth,out exit,out kernel,out user))throw new Exception("CPU unavailable");
            return kernel+user;
        }
        void Add(int id,int parent) {
            if(members.ContainsKey(id))return;
            var next=Process.GetProcessById(id);
            try{
                if(parent==0 || next.StartTime>=members[parent].StartTime) {
                    // Keep the handle so we can also read a helper that exits.
                    // Query only. Sandboxed browser renderers need not
                    // allow a full process handle for resource counters.
                    IntPtr handle=OpenProcess(0x1000,false,id);
                    if(handle==IntPtr.Zero){
                        if(Marshal.GetLastWin32Error()==87 && parent!=0)return;
                        throw new Exception("Process accounting handle unavailable");
                    }
                    handles.Add(id,handle);
                    members.Add(id,next);
                }
            }finally{
                if(!members.ContainsKey(id))next.Dispose();
            }
        }
        void Refresh(){
            Add(root,0);
            if(members[root].HasExited)throw new Exception("Root exited during the sample");
            IntPtr snap=CreateToolhelp32Snapshot(2,0);
            if(snap==new IntPtr(-1))throw new Exception("Process list unavailable");
            var children=new Dictionary<int,List<int>>();
            try{
                Entry entry=new Entry();
                entry.size=(uint)Marshal.SizeOf(typeof(Entry));
                for(bool valid=Process32FirstW(snap,ref entry);valid;valid=Process32NextW(snap,ref entry)) {
                    if(!children.ContainsKey(entry.parent))children.Add(entry.parent,new List<int>());
                    children[entry.parent].Add(entry.pid);
                }
            }finally{CloseHandle(snap);}
            var parents=new Queue<int>(members.Keys);
            while(parents.Count>0){
                int parent=parents.Dequeue();
                if(!children.ContainsKey(parent))continue;
                foreach(int id in children[parent]){
                    if(members.ContainsKey(id))continue;
                    try{
                        Add(id,parent);
                        if(members.ContainsKey(id))parents.Enqueue(id);
                    }catch(ArgumentException){} // already gone
                     catch(InvalidOperationException){}
                }
            }
        }
        double? Gpu(){
            if(counter==IntPtr.Zero || PdhCollectQueryData(query)!=0)return null;
            int bytes=0,count=0;
            IntPtr buffer=IntPtr.Zero;
            try{
                while(true){
                    int before=bytes;
                    uint code=PdhGetFormattedCounterArrayW(counter,0x8200,ref bytes,out count,buffer);
                    if(code==0)break;
                    if(code!=0x800007D2 || bytes<=before)return null;
                    if(buffer!=IntPtr.Zero)Marshal.FreeHGlobal(buffer);
                    buffer=IntPtr.Zero;
                    buffer=Marshal.AllocHGlobal(bytes);
                }
                var engines=new Dictionary<string,double>();
                int stride=Marshal.SizeOf(typeof(Item));
                for(int i=0;i<count;i++){
                    Item item=(Item)Marshal.PtrToStructure(IntPtr.Add(buffer,i*stride),typeof(Item));
                    if(item.load.status>1||item.load.ratio<0||double.IsNaN(item.load.ratio)||double.IsInfinity(item.load.ratio))continue;
                    string label=Marshal.PtrToStringUni(item.name);
                    var found=Regex.Match(label,@"^pid_(\d+)_luid_(.+?)_engtype_");
                    int pid;
                    if(!found.Success || !int.TryParse(found.Groups[1].Value,out pid)||!members.ContainsKey(pid))continue;
                    string key=found.Groups[2].Value;
                    double value;
                    engines.TryGetValue(key,out value);
                    engines[key]=value+item.load.ratio;
                }
                if(engines.Count==0)return null;
                double busiest=0;
                foreach(double value in engines.Values)busiest=Math.Max(busiest,value);
                return Math.Min(100,busiest);
            }finally{
                if(buffer!=IntPtr.Zero)Marshal.FreeHGlobal(buffer);
            }
        }
        public object Read(){
            Refresh();
            double? gpu=Gpu();
            long ticks=0,working=0,privateBytes=0;
            int live=0;
            foreach(Process p in members.Values){
                long began;
                start.TryGetValue(p.Id,out began);
                ticks+=Used(p)-began;
                p.Refresh();
                if(p.HasExited)continue;
                live++;
                working+=p.WorkingSet64;
                privateBytes+=p.PrivateMemorySize64;
            }
            double wall=elapsed.Elapsed.TotalMilliseconds;
            double cores=ticks/10000.0/wall*100;
            return new {wallMs=wall, cpuMs=ticks/10000.0,cpuOneCorePercent=cores,
                cpuSystemPercent=cores/Environment.ProcessorCount,privateMiB=privateBytes/1048576.0,
                workingMiB=working/1048576.0,gpuPercent=gpu,live=live,seen=members.Count};
        }
        public void Dispose(){
            if(query!=IntPtr.Zero)PdhCloseQuery(query);
            foreach(var process in members.Values)process.Dispose();
            foreach(var handle in handles.Values)CloseHandle(handle);
        }
    }
}
'@
Add-Type -Path (Join-Path $PSScriptRoot 'Present.cs') -ReferencedAssemblies System.Drawing
[StudioSample.Tree]::CheckLayout()
if($Check){Write-Output 'Controller compiled and layouts checked';exit 0}
[Console]::WriteLine('ready')
$active=$null
try {
    while($null -ne ($line=[Console]::ReadLine())){
        if($line -match '^(type|wheel) (\d+) (\d+) (\d+) (\d+) (-?\d+) (-?\d+) (\d+)$' -and !$active){
            $result=[StudioSample.Present]::Run($Matches[1],[int]$Matches[2],[int]$Matches[3],[long]$Matches[4],[long]$Matches[5],[int]$Matches[6],[int]$Matches[7],[int]$Matches[8],$Measure.IsPresent)
            [Console]::WriteLine(($result | ConvertTo-Json -Depth 4 -Compress))
        }elseif($Measure -and $line -match '^begin ([1-9][0-9]*)$' -and !$active){
            $active=[StudioSample.Tree]::new([int]$Matches[1])
            [Console]::WriteLine('sampling')
        }elseif($line -eq 'end' -and $active){
            $result=$active.Read()
            $active.Dispose()
            $active=$null
            [Console]::WriteLine(($result | ConvertTo-Json -Compress))
        }else{throw 'Expected begin/end pairs'}
    }
}finally{if($active){$active.Dispose()}}
