// SPDX-License-Identifier: AGPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Net;
using System.Drawing;
using System.Windows.Forms;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Web.Script.Serialization;
using Microsoft.Win32;
using System.Collections.Generic;
class Integration {
    const string Api="https://api.github.com/repos/Mengj1ng/PvPlayer/releases/latest";
    const string Cap=@"Software\PvPlayer\Capabilities";
    const string Prefix=@"Software\Classes\";
    static string dir=AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
    static string exe=Path.Combine(dir,"PvPlayer.exe");
    static string Read(string key,string name){return Registry.GetValue(@"HKEY_CURRENT_USER\"+key,name,null) as string;}
    static void Put(string key,string name,string value){Registry.SetValue(@"HKEY_CURRENT_USER\"+key,name,value);}
    static void Clear(string key,string name,string value){
        using(var k=Registry.CurrentUser.OpenSubKey(key,true))if(k!=null && k.GetValue(name) as string==value)k.DeleteValue(name,false);
    }
    static void Associations(){
        var all=File.ReadAllLines(Path.Combine(dir,"icons","formats.txt"));
        if(!File.Exists(exe)||all.Any(x=>!System.Text.RegularExpressions.Regex.IsMatch(x,"^[a-z0-9]{1,5}$")))throw new InvalidDataException();
        var installed=Read(@"Software\PvPlayer\Installer","InstallPath");
        Guid id;
        bool msi=installed!=null&&String.Equals(installed.TrimEnd('\\'),dir,StringComparison.OrdinalIgnoreCase);
        var form=new Form{Text="PvPlayer  /  文件关联",StartPosition=FormStartPosition.CenterScreen,ClientSize=new Size(598,475),FormBorderStyle=FormBorderStyle.FixedDialog,MaximizeBox=false,MinimizeBox=false,Font=new Font("Microsoft YaHei UI",10),Icon=Icon.ExtractAssociatedIcon(exe)};
        var list=new CheckedListBox{CheckOnClick=true,MultiColumn=true,ColumnWidth=108,IntegralHeight=false};
        list.SetBounds(22,59,554,333);
        var label=new Label{Text="选择格式，再到 Windows 默认应用中确认打开方式。",AutoSize=true,Location=new Point(20,19)};
        var ok=new Button{Text="应用",DialogResult=DialogResult.OK};ok.SetBounds(471,420,102,34);
        var clear=new Button{Text="全部清除"};clear.SetBounds(22,420,115,34);
        clear.Click+=delegate{for(int i=0;i<list.Items.Count;i++)list.SetItemChecked(i,false);};
        var images=new Button{Text="PNG 和 EXR"};images.SetBounds(147,420,120,34);
        images.Click+=delegate{for(int i=0;i<all.Length;i++)if(all[i]=="png"||all[i]=="exr")list.SetItemChecked(i,true);};
        var video=new Button{Text="视频"};video.SetBounds(272,420,60,34);
        var audio=new Button{Text="音频"};audio.SetBounds(336,420,60,34);
        var every=new Button{Text="全部"};every.SetBounds(400,420,60,34);
        Func<string,bool> isAudio=ext=>(" wav mp3 flac ogg aac m4a opus mka wma aiff alac ac3 eac3 dts ape aif m4b oga caf wv amr mp2 ").Contains(" "+ext+" ");
        video.Click+=delegate{for(int i=0;i<all.Length;i++)if(!isAudio(all[i])&&all[i]!="png"&&all[i]!="exr")list.SetItemChecked(i,true);};
        audio.Click+=delegate{for(int i=0;i<all.Length;i++)if(isAudio(all[i]))list.SetItemChecked(i,true);};
        every.Click+=delegate{for(int i=0;i<all.Length;i++)list.SetItemChecked(i,true);};
        form.Controls.AddRange(new Control[]{label,list,ok,images,clear,video,audio,every});
        var selected=all.Select(x=>Read(Cap+@"\FileAssociations","."+x)=="PvPlayer."+x).ToArray();
        for(int i=0;i<all.Length;i++)list.Items.Add(all[i].ToUpperInvariant(),selected[i]);
        if(form.ShowDialog()!=DialogResult.OK)return;
        if(installed!=null&&!msi)throw new IOException("请在已安装的 PvPlayer 中管理关联。");
        var add=new List<string>();var remove=new List<string>();
        for(int i=0;i<all.Length;i++){
            var ext=all[i];bool on=list.GetItemChecked(i);
            if(on==selected[i])continue;
            if(msi){(on?add:remove).Add("Ext"+ext);continue;}
            var key="PvPlayer."+ext;var open="\""+exe+"\" \"%1\"";
            if(on){
                Put(Cap,"ApplicationName","PvPlayer");Put(Cap,"ApplicationDescription","PvPlayer");
                Put(@"Software\RegisteredApplications","PvPlayer",Cap);
                Put(Cap+@"\FileAssociations","."+ext,key);
                Put(Prefix+key+@"\DefaultIcon","","\""+dir+@"\icons\"+ext+".ico\",0");
                Put(Prefix+key+@"\shell\open\command","",open);
                Put(Prefix+"."+ext+@"\OpenWithProgids",key,"");
            }else if(Read(Prefix+key+@"\shell\open\command","")==open){
                Clear(Cap+@"\FileAssociations","."+ext,key);Clear(Prefix+"."+ext+@"\OpenWithProgids",key,"");
                Registry.CurrentUser.DeleteSubKeyTree(Prefix+key,false);
            }
        }
        if(msi && add.Count+remove.Count>0){
            if(!Guid.TryParse(Read(@"Software\PvPlayer\Installer","Product"),out id))throw new IOException("请修复安装。");
            var args="/i "+id.ToString("B")+" /qb /norestart REBOOT=ReallySuppress";
            if(add.Count>0)args+=" ADDLOCAL="+String.Join(",",add);
            if(remove.Count>0)args+=" REMOVE="+String.Join(",",remove);
            using(var p=Process.Start(Path.Combine(Environment.SystemDirectory,"msiexec.exe"),args)){
                p.WaitForExit();if(p.ExitCode!=0&&p.ExitCode!=3010)throw new IOException("更改文件关联失败 "+p.ExitCode);
            }
        }else if(!msi&&list.CheckedItems.Count==0)Clear(@"Software\RegisteredApplications","PvPlayer",Cap);
        Process.Start("ms-settings:defaultapps");
    }
    #pragma warning disable 0649 // Fields populated by JavaScriptSerializer.
    public class Asset{public string name,state,browser_download_url,digest;public long size;}
    public class Release{public bool draft,prerelease;public string tag_name;public Asset[] assets;}
    #pragma warning restore 0649
    static string Hash(string p){using(var s=File.OpenRead(p))using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(s)).Replace("-","").ToLowerInvariant();}
    static string Check(string current,bool download){
        ServicePointManager.SecurityProtocol=SecurityProtocolType.Tls12;
        using(var web=new WebClient()){
            web.Headers[HttpRequestHeader.UserAgent]="PvPlayer/"+current;
            var r=new JavaScriptSerializer().Deserialize<Release>(web.DownloadString(Api));
            var tag=r.tag_name;
            if(r.draft||r.prerelease||!System.Text.RegularExpressions.Regex.IsMatch(tag,@"\Av(0|[1-9]\d{0,7})(\.(0|[1-9]\d{0,7})){2}\z"))throw new InvalidDataException();
            if(new Version(tag.Substring(1))<=new Version(current))return "current";
            string name="PvPlayer-"+tag+"-win-x64-Setup.exe";
            var a=r.assets.Single(x=>x.name==name);
            if(a.state!="uploaded"||a.size<=0||a.size>1073741824||a.browser_download_url!="https://github.com/Mengj1ng/PvPlayer/releases/download/"+tag+"/"+name||
            !System.Text.RegularExpressions.Regex.IsMatch(a.digest,@"\Asha256:[a-f0-9]{64}\z"))throw new InvalidDataException();
            if(!download)return "available "+tag;
            var folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"PvPlayer","Updates");
            Directory.CreateDirectory(folder);
            string target=Path.Combine(folder,name);
            if(!File.Exists(target)){
                var temp=target+"."+Guid.NewGuid().ToString("N")+".part";
                try{
                    using(var s=web.OpenRead(a.browser_download_url))using(var output=File.Open(temp,FileMode.CreateNew)){
                        var buffer=new byte[65536];int n;
                        while((n=s.Read(buffer,0,buffer.Length))>0){if(output.Length+n>a.size)throw new InvalidDataException();output.Write(buffer,0,n);}
                    }
                    if(new FileInfo(temp).Length!=a.size||"sha256:"+Hash(temp)!=a.digest)throw new InvalidDataException();
                    File.Move(temp,target);
                }finally{if(File.Exists(temp))File.Delete(temp);}
            }
            if(new FileInfo(target).Length!=a.size||"sha256:"+Hash(target)!=a.digest)throw new InvalidDataException();
            return "ready "+tag;
        }
    }
    [STAThread] static int Main(string[] args){
        try{
            if(args.Length==2&&(args[0]=="check"||args[0]=="download")){
                var text=Encoding.UTF8.GetBytes(Check(args[1],args[0]=="download"));
                Console.OpenStandardOutput().Write(text,0,text.Length);return 0;
            }
            if(args.Length==1&&args[0]=="formats"){Application.EnableVisualStyles();Associations();return 0;}
        }catch(Exception e){if(args.Length==1)MessageBox.Show(e.Message,"PvPlayer");}
        return 1;
    }
}
