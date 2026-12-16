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

sealed class Setup {
    const string Legacy=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\PvPlayer";
    const string Current=@"Software\PvPlayer\Installer";
    const string Cap=@"Software\PvPlayer\Capabilities\FileAssociations";
    Window w;
    PvFlow flow = new PvFlow();
    PvWindowInput input;
    int page=-1;
    bool selected;
    string previous;
    T Get<T>(string n) where T:class {return (T)w.FindName(n);}
    Button Button(string n){return Get<Button>(n);}
    void Visible(string n,bool show){Get<UIElement>(n).Visibility=show?Visibility.Visible:Visibility.Collapsed;}
    static Stream Resource(string n){return Assembly.GetExecutingAssembly().GetManifestResourceStream(n);}
    static string Hash(Stream stream){using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","");}
    static string Read(string key,string name){return (string)Registry.GetValue(@"HKEY_CURRENT_USER\"+key,name,null);}
    static string Normal(string p){
        if(String.IsNullOrWhiteSpace(p)||p.Length<4||p[1]!=':'||p[2]!='\\'||p.IndexOfAny(new[]{'"','\n','\r','[',']',';'})>=0)throw new IOException("请选择本地磁盘上的独立文件夹。");
        var dir=new DirectoryInfo(p);
        if(dir.Parent==null)throw new IOException("不能安装到磁盘根目录。");
        for(var d=dir;d!=null;d=d.Parent)if(d.Exists && (d.Attributes&FileAttributes.ReparsePoint)!=0)throw new IOException("请选择非链接目录。");
        return dir.FullName.TrimEnd('\\');
    }
    static bool Same(string a,string b){return String.Equals(a.TrimEnd('\\'),b.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase);}
    Setup(){
        using(var x=Resource("Setup.xaml"))w=(Window)XamlReader.Load(x);
        double fit=Math.Min(1,Math.Min(SystemParameters.WorkArea.Width/w.Width,SystemParameters.WorkArea.Height/w.Height));
        w.Width*=fit;w.Height*=fit;
        input=new PvWindowInput(w,Get<Grid>("Brand"),Get<Grid>("Header"));
        Get<Canvas>("Signal").Children.Add(flow);
        var lines=new StringBuilder();
        for(int i=-4;i<=4;i++)lines.AppendFormat("M{0},124 V380 M30,{1} H294 ",162+32*i,252+32*i);
        Get<Panel>("GridLines").Children.Add(new System.Windows.Shapes.Path{Data=Geometry.Parse(lines.ToString()),Stroke=Brushes.LightSteelBlue,StrokeThickness=.55});
        Get<TextBlock>("VersionLabel").Text="v"+Payload.Version;
        previous=Read(Current,"InstallPath")??Read(Legacy,"InstallLocation");
        var path=Get<TextBox>("PathBox");
        path.Text=(previous??Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Programs\PvPlayer")).TrimEnd('\\');
        Button("Browse").Click+=delegate{
            try{var folder=PvFolder.Pick(new WindowInteropHelper(w).Handle,path.Text,"选择安装位置 · 自动添加 PvPlayer 子文件夹","选择文件夹");
                if(folder!=null){path.Text=folder;path.CaretIndex=folder.Length;path.ScrollToEnd();}}
            catch(Exception e){MessageBox.Show(w,e.Message,"无法选择文件夹");}
        };
        Button("Next").Click+=delegate{
            switch(page){
                case 0:Show(1,null);break;
                case 1:Run();break;
                case 4:if(selected)Process.Start("ms-settings:defaultapps");w.Close();break;
                case 5:Show(0,null);break;
            }
        };
        Button("Back").Click+=delegate{if(page==1)Show(0,null);else w.Close();};
        w.Closing+=delegate(object a,System.ComponentModel.CancelEventArgs b){b.Cancel=page==3;};
        w.Loaded+=delegate{foreach(string n in new[]{"Next","Back","Browse","Cancel","Audio","Transport","Video","Png","Exr"})PvInteractions.Bind(Get<System.Windows.Controls.Primitives.ButtonBase>(n));};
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
        Visible("Next",id!=3);Visible("Back",id<=1);Button("Cancel").IsEnabled=id!=3;
        Button("Back").Content=id==0?"取消":"←   返回";
        Get<TextBlock>("Heading").Text=new[]{"安装 PvPlayer","选择文件关联","","正在校验和安装","安装完成","安装未完成"}[id];
        Get<TextBlock>("Step").Text=new[]{"01   安装位置","02   文件关联","","Windows Installer","完成","需要检查"}[id];
        Get<TextBlock>("Body").Text=new[]{"选择安装位置。升级时保留你的偏好设置。","选择要注册的格式，再到 Windows 中确认默认应用。留空会保留原有选择。","",Get<TextBox>("PathBox").Text,selected?"在 Windows 默认应用中确认所选格式。":"可以从桌面或开始菜单打开 PvPlayer。",error}[id];
        Button("Next").Content=new[]{"下一步  →","开始安装","","",selected?"设置默认应用":"完成","返回检查"}[id];
        PvInteractions.Reveal(panel,!motion,old<0);
    }
    async void Run(){
        try{
            string folder=Normal(Get<TextBox>("PathBox").Text);
            if(previous!=null&&!Same(folder,previous))throw new IOException("请在原目录升级，或先卸载旧版再选择新位置。");
            if(Directory.Exists(folder)&&Directory.EnumerateFileSystemEntries(folder).Any()&&
              (previous==null||!File.Exists(Path.Combine(folder,"PvPlayer.exe"))))throw new IOException("请选择空文件夹，避免覆盖已有文件。");
            if(Process.GetProcessesByName("PvPlayer").Any(p=>Same(p.MainModule.FileName,Path.Combine(folder,"PvPlayer.exe"))))
                throw new IOException("请先从托盘完全退出 PvPlayer。");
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
            await Task.Run(()=>Install(folder,String.Join(",",features)));
            Show(4,null);
        }catch(Exception e){Show(5,e.GetBaseException().Message);}
    }
    static void Install(string folder,string features){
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
                "/i \""+msi+"\" /qn /norestart /L!wme \""+log+"\" INSTALLDIR=\""+folder+"\" ADDLOCAL="+features){UseShellExecute=false};
            using(var p=Process.Start(info)){
                p.WaitForExit();
                if(p.ExitCode!=0 && p.ExitCode!=3010)throw new IOException("Windows Installer 错误 "+p.ExitCode+"，请查看 "+log);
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
    }
    static void Retire(string dir,string name,string digest){
        string path=Path.Combine(dir,name);
        try{
            if(!File.Exists(path)||(File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)return;
            using(var f=File.OpenRead(path))if(Hash(f)!=digest)return;
            File.Delete(path);
        }catch(IOException){}catch(UnauthorizedAccessException){}
    }
    [STAThread] public static int Main(string[] args){
        try{
            if(args.Length==1 && args[0]=="--verify"){
                using(var stream=Resource("PvPlayer.msi"))if(Hash(stream)!=Payload.Sha)return 2;
                var check=new Setup();foreach(int id in new[]{1,3,4,5,0})check.Show(id,"test");
                check.w.Measure(new Size(834,528));check.w.Arrange(new Rect(0,0,834,528));check.w.Close();
                return 0;
            }
            new Setup().w.ShowDialog();return 0;
        }catch(Exception e){if(args.Length==0)MessageBox.Show(e.Message,"PvPlayer");else Console.Error.WriteLine(e);return 1;}
    }
}
