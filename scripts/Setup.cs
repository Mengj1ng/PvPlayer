// SPDX-License-Identifier: AGPL-3.0-or-later
// A compiled desktop UI for Windows Installer. No scripts or dynamic code.
using System;
using System.IO;
using System.Diagnostics;
using System.Linq;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Markup;
using System.Reflection;
using System.Security.Cryptography;
using Microsoft.Win32;
using System.Threading.Tasks;
using System.Text;
using System.Runtime.InteropServices;
using Drawing=System.Drawing;

sealed class Setup {
    const string Legacy=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\PvPlayer";
    const string Current=@"Software\PvPlayer\Installer";
    const string Cap=@"Software\PvPlayer\Capabilities\FileAssociations";
    Window w;
    PvFlow flow = new PvFlow();
    PvWindowInput input;
    const int InstallerBusy=2;
    int page=-1;
    bool selected;
    InstallState state;
    bool measuring;
    T Get<T>(string n) where T:class {return (T)w.FindName(n);}
    Button Button(string n){return Get<Button>(n);}
    void Visible(string n,bool show){Get<UIElement>(n).Visibility=show?Visibility.Visible:Visibility.Collapsed;}
    static Stream Resource(string n){return Assembly.GetExecutingAssembly().GetManifestResourceStream(n);}
    static string Hash(Stream stream){using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","");}
    static string Read(string key,string name){return Registry.GetValue(@"HKEY_CURRENT_USER\"+key,name,null) as string;}
    [DllImport("msi.dll",CharSet=CharSet.Unicode)]
    static extern uint MsiGetProductInfo(string product,string field,StringBuilder value,ref uint count);
    static string Info(string product,string field){
        var buffer=new StringBuilder(1024);
        uint length=(uint)buffer.Capacity;
        return MsiGetProductInfo(product,field,buffer,ref length)==0?buffer.ToString():null;
    }
    enum Mode { Fresh, Upgrade, Repair, Newer, Invalid }
    sealed class InstallState {
        public Mode Action;
        public string Path,Version,Problem;
        public bool Blocked {get{return Action==Mode.Newer || Action==Mode.Invalid;}}
    }
    static InstallState Existing(string folder,string version){
        Version v;
        if(!Version.TryParse(version,out v) || v.Build<0 || String.IsNullOrWhiteSpace(folder))
            return new InstallState{Action=Mode.Invalid,Problem="安装记录不完整，请在 Windows 设置中检查已安装的 PvPlayer。"};
        int compare=new Version(v.ToString(3)).CompareTo(new Version(Payload.Version));
        return new InstallState{Path=Normal(folder),Version=v.ToString(3),
            Action=compare<0?Mode.Upgrade:compare==0?Mode.Repair:Mode.Newer};
    }
    static InstallState Detect(){
        // Portable folders have no installer registration. Never infer an
        // installation by looking for an exe, shortcut or file association.
        try{
            string product=Read(Current,"Product");
            Guid code;
            if(Guid.TryParse(product,out code)){
                string version=Info(product,"VersionString");
                if(Info(product,"ProductName")=="PvPlayer" && Info(product,"Publisher")=="Mengjing_moe"){
                    // Same deterministic product identity as Get-PvId in msi.ps1.
                    using(var sha=SHA256.Create()){
                        var id=new Guid(sha.ComputeHash(Encoding.UTF8.GetBytes("msi-"+version)).Take(16).ToArray());
                        if(id!=code)return Existing(null,null);
                    }
                    return Existing(Read(Current,"InstallPath"),version);
                }
            }
            string legacy=Read(Legacy,"InstallLocation");
            if(!String.IsNullOrWhiteSpace(legacy) && Read(Legacy,"DisplayName")=="PvPlayer" && Read(Legacy,"Publisher")=="Mengjing_moe"
                && String.Equals(Read(Legacy,"UninstallString"),"\""+Path.Combine(legacy,"Uninstall.exe")+"\"",StringComparison.OrdinalIgnoreCase))
                return Existing(legacy,Read(Legacy,"DisplayVersion"));
            if(product!=null || Read(Current,"InstallPath")!=null)return Existing(null,null);
            return new InstallState{Action=Mode.Fresh};
        }catch(Exception e){return new InstallState{Action=Mode.Invalid,Problem=e.Message};}
    }
    static string Normal(string p){
        if(String.IsNullOrWhiteSpace(p)||p.Length<4||p[1]!=':'||p[2]!='\\'||p.IndexOfAny(new[]{'"','\n','\r','[',']',';'})>=0)throw new IOException("请选择本地磁盘上的独立文件夹。");
        var dir=new DirectoryInfo(p);
        if(dir.Parent==null)throw new IOException("不能安装到磁盘根目录。");
        for(var d=dir;d!=null;d=d.Parent)if(d.Exists && (d.Attributes&FileAttributes.ReparsePoint)!=0)throw new IOException("请选择非链接目录。");
        return dir.FullName.TrimEnd('\\');
    }
    static bool Same(string a,string b){return String.Equals(a.TrimEnd('\\'),b.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase);}
    Setup(Task<InstallState> detected){
        using(var x=Resource("Setup.xaml"))w=(Window)XamlReader.Load(x);
        double fit=Math.Min(1,Math.Min(SystemParameters.WorkArea.Width/w.Width,SystemParameters.WorkArea.Height/w.Height));
        w.Width*=fit;w.Height*=fit;
        input=new PvWindowInput(w,Get<Grid>("Brand"),Get<Grid>("Header"));
        Get<Canvas>("Signal").Children.Add(flow);
        var lines=new StringBuilder();
        for(int i=-4;i<=4;i++)lines.AppendFormat("M{0},124 V380 M30,{1} H294 ",162+32*i,252+32*i);
        Get<Panel>("GridLines").Children.Add(new System.Windows.Shapes.Path{Data=Geometry.Parse(lines.ToString()),Stroke=Brushes.LightSteelBlue,StrokeThickness=.55});
        Get<TextBlock>("VersionLabel").Text="v"+Payload.Version;
        var path=Get<TextBox>("PathBox");
        Button("Browse").Click+=delegate{
            try{var folder=PvFolder.Pick(new WindowInteropHelper(w).Handle,path.Text,"选择安装位置 · 自动添加 PvPlayer 子文件夹","选择文件夹");
                if(folder!=null){path.Text=folder;path.CaretIndex=folder.Length;path.ScrollToEnd();}}
            catch(Exception e){Show(5,"无法选择文件夹。"+e.Message);}
        };
        Button("Next").Click+=delegate{
            switch(page){
                case 0:if(state!=null&&!state.Blocked)Show(1,null);break;
                case 1:case InstallerBusy:Run();break;
                case 4:if(selected)Process.Start("ms-settings:defaultapps");w.Close();break;
                case 5:Show(0,null);break;
            }
        };
        Button("Back").Click+=delegate{if(page==InstallerBusy)Show(1,null);else if(page==1)Show(0,null);else w.Close();};
        w.Closing+=delegate(object a,System.ComponentModel.CancelEventArgs b){b.Cancel=page==3;};
        w.Loaded+=delegate{foreach(string n in new[]{"Next","Back","Browse","Cancel","Audio","Transport","Video","Png","Exr"})PvInteractions.Bind(Get<System.Windows.Controls.Primitives.ButtonBase>(n));};
        if(detected.IsCompleted)Configure(detected.Result);
        else {
            Show(0,null);
            w.Loaded+=async delegate {
                var result=await detected;
                if(w.IsVisible)Configure(result);
            };
        }
    }
    void Configure(InstallState found){
        state=found;
        var path=Get<TextBox>("PathBox");
        path.Text=found.Path??Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Programs\PvPlayer");
        path.IsReadOnly=found.Action!=Mode.Fresh;
        path.ToolTip=path.IsReadOnly?path.Text:null;
        Visible("Browse",!path.IsReadOnly);
        Grid.SetColumnSpan(Get<Border>("PathFrame"),path.IsReadOnly?2:1);
        Get<TextBlock>("LocationTitle").Text=path.IsReadOnly?"原安装目录":"安装位置";
        Show(0,null);
    }
    void Show(int id,string error){
        int old=page;page=id;
        bool motion=SystemParameters.ClientAreaAnimation&&!input.KeyboardPage;
        input.KeyboardPage=false;
        var panel=Get<Panel>("Page");
        if(old>=0 && panel.ActualWidth>0 && motion){
            var image=Get<Image>("Previous");
            var bitmap=new System.Windows.Media.Imaging.RenderTargetBitmap((int)Math.Ceiling(panel.ActualWidth),(int)Math.Ceiling(panel.ActualHeight),96,96,PixelFormats.Pbgra32);
            bitmap.Render(panel);image.Source=bitmap;
            image.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(.85,0,TimeSpan.FromMilliseconds(90)));
        }
        flow.Select(id,motion);
        var rail=Get<Border>("RailTwo").RenderTransform;
        double x=id==0?0:1;
        rail.BeginAnimation(ScaleTransform.ScaleXProperty,new DoubleAnimation(x,TimeSpan.FromMilliseconds(motion?230:0)){EasingFunction=new CubicEase{EasingMode=EasingMode.EaseOut}});
        Visible("Location",id==0);Visible("Includes",id==0);Visible("Options",id==1);Visible("KeepBox",false);
        Visible("Busy",id==3);Get<ProgressBar>("Busy").IsIndeterminate=id==3;
        Visible("Next",id!=3);Visible("Back",id<=1 || id==InstallerBusy);Button("Cancel").IsEnabled=id!=3;
        Button("Back").Content=id==0?"取消":"←   返回";
        Get<TextBlock>("Heading").Text=new[]{"安装 PvPlayer","选择文件关联","其他安装正在进行","正在校验和安装","安装完成","安装未完成"}[id];
        Get<TextBlock>("Step").Text=new[]{"01   安装位置","02   文件关联","Windows Installer · 1618","Windows Installer","完成","需要检查"}[id];
        Get<TextBlock>("Body").Text=new[]{"选择安装位置。升级时保留你的偏好设置。","选择要注册的格式，再到 Windows 中确认默认应用。留空会保留原有选择。",
            "请等其他软件安装或更新完成后，再点击「重试」。\n已保留你的安装位置和文件关联选项。",
            Get<TextBox>("PathBox").Text,selected?"在 Windows 默认应用中确认所选格式。":"可以从桌面或开始菜单打开 PvPlayer。",error}[id];
        Button("Next").Content=new[]{"下一步  →","开始安装","重试","",selected?"设置默认应用":"完成","返回检查"}[id];
        Button("Next").IsEnabled=state!=null&&!state.Blocked;
        if(id==0 && (state==null || state.Action!=Mode.Fresh)){
            var heading=Get<TextBlock>("Heading");
            var body=Get<TextBlock>("Body");
            Visible("Location",state!=null && state.Path!=null);
            Visible("Includes",state!=null && !state.Blocked);
            if(state==null || state.Action==Mode.Invalid){
                heading.Text=state==null?"正在检查安装记录":"无法确认安装位置";
                body.Text=state==null?"正在读取当前用户的安装信息。":state.Problem;
            }else{
                heading.Text=state.Action==Mode.Newer?"已安装更高版本":state.Action==Mode.Repair?"修复 PvPlayer":"更新 PvPlayer";
                body.Text=state.Action==Mode.Newer?"已安装 v"+state.Version+"，无法降级到 v"+Payload.Version+"。":
                    state.Action==Mode.Repair?"已安装 v"+state.Version+"，可在原目录修复程序文件。":
                    "v"+state.Version+"  →  v"+Payload.Version+"    在原目录更新，保留偏好设置。";
                Get<TextBlock>("Step").Text="01   已检测到安装版";
            }
            if(state!=null && state.Blocked){Visible("Next",false);Button("Back").Content="关闭";}
        }
        if(state!=null && (state.Action==Mode.Upgrade || state.Action==Mode.Repair)){
            var verb=state.Action==Mode.Upgrade?"更新":"修复";
            if(id==1)Button("Next").Content="开始"+verb;
            if(id==3)Get<TextBlock>("Heading").Text="正在校验和"+verb;
            if(id==4)Get<TextBlock>("Heading").Text=verb+"完成  ·  v"+Payload.Version;
        }
        PvInteractions.Reveal(panel,!motion,old<0);
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr GetProp(IntPtr hwnd,string name);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr hwnd,uint msg,IntPtr w,IntPtr l,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
    static IntPtr Resident(int id){
        var h=IntPtr.Zero;
        while((h=FindWindowEx(IntPtr.Zero,h,"PvPlayer.Main.1",null))!=IntPtr.Zero){
            int pid;
            if(GetWindowThreadProcessId(h,out pid)!=0 && pid==id && !IsWindowVisible(h)
                && GetProp(h,"PvPlayer.Sleeping.1")==h)return h;
        }
        return IntPtr.Zero;
    }
    internal static void WaitForPlayer(string exe, bool legacy){
        var players=Process.GetProcessesByName("PvPlayer");
        try{
            var pending=new List<Process>();
            foreach(var p in players){
                try{
                    if(p.HasExited || !Same(p.MainModule.FileName,exe))continue;
                    var h=Resident(p.Id);
                    if(h==IntPtr.Zero){pending.Add(p);continue;}
                    IntPtr reply;
                    if(SendMessageTimeout(h,0x8000+68,IntPtr.Zero,IntPtr.Zero,2,2000,out reply)==IntPtr.Zero)
                        throw new IOException("后台播放器未响应。请完全退出后重试。");
                    // Legacy players have no retire command. WM_QUIT runs their
                    // normal message-loop cleanup. Never target an active HWND.
                    if(reply==IntPtr.Zero && legacy && Resident(p.Id)==h)
                        PostMessage(h,0x12,IntPtr.Zero,IntPtr.Zero);
                    else if(reply.ToInt64()!=1)
                        throw new IOException("播放器正在使用或有任务未完成，请稍后重试。");
                    pending.Add(p);
                }catch(InvalidOperationException){if(!p.HasExited)throw;}
            }
            var clock=Stopwatch.StartNew();
            foreach(var p in pending){
                if(!p.WaitForExit(Math.Max(0,5000-(int)clock.ElapsedMilliseconds)))
                    throw new IOException("播放器仍在使用。请保存工作并完全退出，再重试更新。");
            }
        }finally{foreach(var p in players)p.Dispose();}
    }
    async void Run(){
        if(measuring || state==null || state.Blocked || (page!=1 && page!=InstallerBusy))return;
        try{
            string folder=Normal(Get<TextBox>("PathBox").Text);
            var previous=state.Path;
            if(previous!=null&&!Same(folder,previous))throw new IOException("请在原目录升级，或先卸载旧版再选择新位置。");
            var exe=Path.Combine(folder,"PvPlayer.exe");
            if(Directory.Exists(folder)&&Directory.EnumerateFileSystemEntries(folder).Any()){
                if(previous==null)throw new IOException("请选择空文件夹，避免覆盖便携版或已有文件。");
                if(!File.Exists(exe) && !(File.Exists(Path.Combine(folder,"libmpv-2.dll")) && File.Exists(Path.Combine(folder,"PvPlayer.ico"))))
                    throw new IOException("原目录与安装记录不符。请先在 Windows 设置中检查已安装的 PvPlayer。");
            }
            var features=new List<string>{"Player"};
            selected=false;
            foreach(var ext in Payload.Formats.Split(',')){
                var group=ext=="png"?"Png":ext=="exr"?"Exr":(" ts mts m2ts m2t trp tod ").Contains(" "+ext+" ")?"Transport":
                 (" wav mp3 flac ogg aac m4a opus mka wma aiff alac ac3 eac3 dts ape aif m4b oga caf wv amr mp2 ").Contains(" "+ext+" ")?"Audio":"Video";
                bool chosen=Get<CheckBox>(group).IsChecked==true;
                selected|=chosen;
                if(chosen||Read(Cap,"."+ext)=="PvPlayer."+ext)features.Add("Ext"+ext);
            }
            Show(3,null);
            bool installed=await Task.Run(()=>{
                var current=Detect();
                if(current.Action!=state.Action || current.Version!=state.Version || current.Path!=state.Path)
                    throw new IOException("安装记录已变化，请重新打开安装程序。");
                Version old;
                if(previous!=null)WaitForPlayer(exe,Version.TryParse(current.Version,out old) && old<new Version(2,1,2));
                return Install(folder,String.Join(",",features),state.Action==Mode.Repair);
            });
            Show(installed?4:InstallerBusy,null);
        }catch(Exception e){Show(5,e.GetBaseException().Message);}
    }
    static bool MsiCompleted(int code,string log){
        // 1618 can occur before MSI opens a transaction or writes any useful log.
        if(code==1618)return false;
        if(code!=0 && code!=3010)throw new IOException("Windows Installer 错误 "+code+"，请查看 "+log);
        return true;
    }
    static bool Install(string folder,string features,bool repair){
        string cache=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"PvPlayer","Packages");
        Directory.CreateDirectory(cache);
        var msi=Path.Combine(cache,"PvPlayer-"+Payload.Version+"-"+Payload.Sha.Substring(0,12)+".msi");
        if(!File.Exists(msi)){
            string temp=msi+"."+Guid.NewGuid().ToString("N")+".part";
            try{
                using(var dst=File.Open(temp,FileMode.CreateNew))using(var src=Resource("PvPlayer.msi"))src.CopyTo(dst);
                File.Move(temp,msi);
            }finally{if(File.Exists(temp))File.Delete(temp);}
        }
        using(var file=File.OpenRead(msi)){
            if(Hash(file)!=Payload.Sha)throw new IOException("安装文件校验失败，请重新下载。");
            string log=Path.Combine(cache,"install.log");
            var info=new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"msiexec.exe"),
                "/i \""+msi+"\" /qn /norestart /L!wme \""+log+"\" INSTALLDIR=\""+folder+"\" ADDLOCAL="+features+
                (repair?" REINSTALL=ALL REINSTALLMODE=vamus":"")){UseShellExecute=false};
            using(var p=Process.Start(info)){
                p.WaitForExit();
                if(!MsiCompleted(p.ExitCode,log))return false;
            }
        }
        var old=Read(Legacy,"InstallLocation");
        if(old!=null && Same(old,folder)&&Same(Read(Current,"InstallPath")??"",folder)
            &&Read(Legacy,"UninstallString")=="\""+Path.Combine(folder,"Uninstall.exe")+"\""){
            Registry.CurrentUser.DeleteSubKey(Legacy,false);
            // Only retire byte-identical helpers from the published 1.0.0 payload.
            // Never execute the previous uninstaller or delete arbitrary manifest entries.
            Retire(folder,"PvIntegration.ps1","30AAD0EB41E7D50ABCACC0B4A6070541F11B6CFDBD02F56D47DB1BFC67BFDD8E");
            Retire(folder,"Uninstall.exe","9D7024618A17F6769FBAB9ED9B23B2F7C9BAC9354E1AD9DDF2FF5DD5CF7952EB");
        }
        return true;
    }
    static void Retire(string dir,string name,string digest){
        string path=Path.Combine(dir,name);
        try{
            if(!File.Exists(path)||(File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)return;
            using(var f=File.OpenRead(path))if(Hash(f)!=digest)return;
            File.Delete(path);
        }catch(IOException){}catch(UnauthorizedAccessException){}
    }
    static void Verify(){
        LaunchCard.VerifyArtwork();
        using(var stream=Resource("PvPlayer.msi"))if(Hash(stream)!=Payload.Sha)throw new IOException("MSI hash mismatch");
        VerifyWizard();
    }
    internal static void VerifyWizard(){
        var actual=Detect();
        if(MsiCompleted(1618,"") || !MsiCompleted(0,"") || !MsiCompleted(3010,""))
            throw new InvalidOperationException("Incorrect Windows Installer result");
        try{
            MsiCompleted(1603,"install.log");
            throw new InvalidOperationException("Unexpected MSI error ignored");
        }catch(IOException e){if(!e.Message.Contains("1603") || !e.Message.Contains("install.log"))throw;}
        if(Existing(@"C:\PvPlayer","1.0.0").Action!=Mode.Upgrade ||
           Existing(@"C:\PvPlayer",Payload.Version).Action!=Mode.Repair ||
           Existing(@"C:\PvPlayer","999.0.0").Action!=Mode.Newer ||
           Existing(null,null).Action!=Mode.Invalid)
            throw new InvalidOperationException("Incorrect upgrade version comparison");
        var check=new Setup(Task.FromResult(actual));
        var path=check.Get<TextBox>("PathBox");
        var display=check.Get<TextBlock>("Body");
        var next=check.Button("Next");
        Console.WriteLine("Installed={0} Mode={1} Path={2}",actual.Version,actual.Action,path.Text);
        foreach(var sample in new[]{
            new InstallState{Action=Mode.Fresh},
            Existing(@"C:\Test Space\播放器\PvPlayer\","1.0.0"),
            Existing(@"C:\PvPlayer",Payload.Version),
            Existing(@"C:\PvPlayer","999.0.0"),
            Existing(null,"broken"),actual}){
            check.Configure(sample);
            if(sample.Blocked==next.IsEnabled || path.IsReadOnly!=(sample.Action!=Mode.Fresh)
                || (sample.Path!=null && (sample.Path!=path.Text || !display.Text.Contains(sample.Version)
                    || check.Button("Browse").Visibility!=Visibility.Collapsed)))
                throw new InvalidOperationException("Incorrect install state: "+sample.Action);
            if(!sample.Blocked){
                var png=check.Get<CheckBox>("Png");
                png.IsChecked=true;
                var folder=path.Text;
                foreach(int id in new[]{1,3,InstallerBusy,3,InstallerBusy,3,4,5,0}){
                    check.Show(id,"test");
                    if(id==1 && sample.Action==Mode.Upgrade && (string)next.Content!="开始更新")throw new InvalidOperationException("Upgrade button");
                    if(id==InstallerBusy && (!next.IsEnabled || next.Visibility!=Visibility.Visible ||
                       (string)next.Content!="重试" || !display.Text.Contains("重试") || !check.Button("Cancel").IsEnabled ||
                       path.Text!=folder || png.IsChecked!=true))
                        throw new InvalidOperationException("Cannot retry busy installer with previous choices");
                    if(id==3 && (next.Visibility==Visibility.Visible || check.Button("Cancel").IsEnabled))
                        throw new InvalidOperationException("Unexpected input during installation");
                }
            }
            check.w.Measure(new Size(834,528));check.w.Arrange(new Rect(0,0,834,528));
        }
        check.w.Close();
    }
    [STAThread] public static int Main(string[] args){
        try{
            if(args.Length==1 && args[0]=="--verify"){
                Verify();
                return 0;
            }
            bool probe=args.Length==1 && args[0]=="--measure-startup";
            var start=probe?Process.GetCurrentProcess().StartTime:DateTime.Now;
            var detect=Task.Run(()=>Detect());
            using(var card=new LaunchCard()){
                var first=DateTime.Now;
                var setup=new Setup(detect);
                setup.measuring=probe;
                var window=setup.w;
                if(probe){window.IsHitTestVisible=false;window.ShowActivated=false;}
                window.ContentRendered+=async delegate{
                    card.Dispose();
                    if(probe){
                        await detect;
                        await window.Dispatcher.InvokeAsync(delegate{},System.Windows.Threading.DispatcherPriority.ContextIdle);
                        Console.WriteLine("card_ms={0:F0} ready_ms={1:F0} mode={2}",card.Painted?(first-start).TotalMilliseconds:-1,(DateTime.Now-start).TotalMilliseconds,detect.Result.Action);
                        window.Close();
                    }
                };
                window.ShowDialog();
            }
            return 0;
        }catch(Exception e){if(args.Length==0)PlayerDialog.Error("无法启动安装向导",e.Message);else Console.Error.WriteLine(e);return 1;}
    }
}

// Give immediate feedback while WPF parses the wizard and MSI registration
// is queried. This uses the in-process system static control, no helper exe.
sealed class LaunchCard:IDisposable {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowEx(int ex,string cls,string title,int style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr instance,IntPtr param);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int n);
    [DllImport("user32.dll")] static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr w,uint msg,IntPtr p,IntPtr q);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr w,int cmd);
    [DllImport("user32.dll")] static extern bool UpdateWindow(IntPtr w);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr w);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] static extern IntPtr CreateRoundRectRgn(int x,int y,int w,int h,int rx,int ry);
    [DllImport("user32.dll")] static extern int SetWindowRgn(IntPtr w,IntPtr region,bool redraw);
    IntPtr window,bitmap;
    public bool Painted {get;private set;}
    static void Paint(Drawing.Bitmap image,float scale){
        // Framework DrawIcon can misinterpret PNG-compressed ICO frames.
        // Keep the same SVG artwork, decoded as a single RGBA image.
        using(var g=Drawing.Graphics.FromImage(image))
        using(var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream("Logo.png"))
        using(var logo=new Drawing.Bitmap(stream))
        using(var title=new Drawing.Font("Segoe UI",18,Drawing.FontStyle.Bold,Drawing.GraphicsUnit.Pixel))
        using(var text=new Drawing.Font("Microsoft YaHei UI",12,Drawing.GraphicsUnit.Pixel)){
            g.Clear(Drawing.Color.FromArgb(20,23,30));
            g.ScaleTransform(scale,scale);
            g.InterpolationMode=Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
            g.PixelOffsetMode=Drawing.Drawing2D.PixelOffsetMode.Half;
            g.DrawImage(logo,new Drawing.Rectangle(22,22,40,40),0,0,logo.Width,logo.Height,Drawing.GraphicsUnit.Pixel);
            g.PixelOffsetMode=Drawing.Drawing2D.PixelOffsetMode.Default;
            g.DrawString("PvPlayer",title,Drawing.Brushes.White,75,16);
            g.DrawString("正在准备安装向导    ·    v"+Payload.Version,text,Drawing.Brushes.LightSteelBlue,76,46);
        }
    }
    public static void VerifyArtwork(){
        // Probe solid interiors and the transparent corner, away from antialiasing.
        foreach(float scale in new[]{1f,1.25f,1.5f,1.75f,2f,2.5f,3f,4f}){
            using(var image=new Drawing.Bitmap((int)(308*scale),(int)(84*scale),Drawing.Imaging.PixelFormat.Format24bppRgb)){
                Paint(image,scale);
                Func<int,int,int> rgb=(x,y)=>image.GetPixel((int)(x*scale),(int)(y*scale)).ToArgb()&0xffffff;
                if(rgb(23,23)!=0x14171e || rgb(30,42)!=0x113e76 || rgb(42,42)!=0xffffff || rgb(56,42)!=0x113e76)
                    throw new InvalidOperationException("Setup logo rendering failed at scale "+scale);
            }
        }
    }
    public LaunchCard(){
        try{
            SetProcessDPIAware();
            float scale=GetDpiForSystem()/96f;
            int w=(int)(308*scale),h=(int)(84*scale);
            using(var image=new Drawing.Bitmap(w,h,Drawing.Imaging.PixelFormat.Format24bppRgb)){
                Paint(image,scale);
                bitmap=image.GetHbitmap();
            }
            // WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP | SS_BITMAP
            window=CreateWindowEx(0x08000080,"STATIC","PvPlayer",unchecked((int)0x8000000e),
                (GetSystemMetrics(0)-w)/2,(GetSystemMetrics(1)-h)/2,w,h,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
            if(window==IntPtr.Zero)return;
            SendMessage(window,0x172,IntPtr.Zero,bitmap);
            var r=CreateRoundRectRgn(0,0,w+1,h+1,(int)(18*scale),(int)(18*scale));
            if(r!=IntPtr.Zero&&SetWindowRgn(window,r,false)==0)DeleteObject(r);
            ShowWindow(window,4);
            Painted=UpdateWindow(window);
        }catch(Exception){Dispose();} // The main wizard remains usable on older systems.
    }
    public void Dispose(){
        if(window!=IntPtr.Zero){
            var copy=SendMessage(window,0x172,IntPtr.Zero,IntPtr.Zero);
            if(copy!=IntPtr.Zero && copy!=bitmap)DeleteObject(copy);
            DestroyWindow(window);window=IntPtr.Zero;
        }
        if(bitmap!=IntPtr.Zero){DeleteObject(bitmap);bitmap=IntPtr.Zero;}
    }
}
