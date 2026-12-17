// SPDX-License-Identifier: AGPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Net;
using System.Diagnostics;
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
        var selected=all.Select(x=>Read(Cap+@"\FileAssociations","."+x)=="PvPlayer."+x).ToArray();
        var chosen=PlayerDialog.Formats(all,selected,false);
        if(chosen==null)return;
        if(installed!=null&&!msi)throw new IOException("请在已安装的 PvPlayer 中管理关联。");
        var add=new List<string>();var remove=new List<string>();
        for(int i=0;i<all.Length;i++){
            var ext=all[i];bool on=chosen[i];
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
        }else if(!msi&&!chosen.Any(x=>x))Clear(@"Software\RegisteredApplications","PvPlayer",Cap);
        Process.Start("ms-settings:defaultapps");
    }
    #pragma warning disable 0649 // Fields populated by JavaScriptSerializer.
    public class Asset{public string name,state,browser_download_url,digest;public long size;}
    public class Release{public bool draft,prerelease;public string tag_name;public Asset[] assets;}
    #pragma warning restore 0649
    sealed class ReleaseClient:WebClient{
        // A proxy may accept the TLS tunnel request and never answer, before
        // HttpWebRequest starts its own read timeout. Bound that phase too.
        public T Connect<T>(Func<T> open,int timeout){
            var task=System.Threading.Tasks.Task.Run(open);
            using(var wait=((IAsyncResult)task).AsyncWaitHandle){
                if(!wait.WaitOne(timeout))throw new WebException("Connection timed out",WebExceptionStatus.Timeout);
            }
            return task.GetAwaiter().GetResult();
        }
        protected override WebRequest GetWebRequest(Uri uri){
            var request=base.GetWebRequest(uri);
            request.Timeout=uri.AbsoluteUri==Api?9000:30000;
            var http=request as HttpWebRequest;
            if(http!=null)http.ReadWriteTimeout=request.Timeout;
            return request;
        }
    }
    internal static string Check(string current,bool download,string folder,Action<string> report){
        ServicePointManager.SecurityProtocol=SecurityProtocolType.Tls12;
        using(var web=new ReleaseClient()){
            web.Headers[HttpRequestHeader.UserAgent]="PvPlayer/"+current;
            var json=web.Connect(()=>web.DownloadString(Api),9000);
            var r=new JavaScriptSerializer().Deserialize<Release>(json);
            var tag=r.tag_name;
            if(r.draft||r.prerelease||!System.Text.RegularExpressions.Regex.IsMatch(tag,@"\Av(0|[1-9]\d{0,7})(\.(0|[1-9]\d{0,7})){2}\z"))throw new InvalidDataException();
            if(new Version(tag.Substring(1))<=new Version(current))return "current";
            if(!download)return "available "+tag;
            string name="PvPlayer-"+tag+"-win-x64-Setup.exe";
            var a=r.assets.Single(x=>x.name==name);
            if(a.state!="uploaded"||a.size<=0||a.size>1073741824||a.browser_download_url!="https://github.com/Mengj1ng/PvPlayer/releases/download/"+tag+"/"+name||
            !System.Text.RegularExpressions.Regex.IsMatch(a.digest,@"\Asha256:[a-f0-9]{64}\z"))throw new InvalidDataException();
            Directory.CreateDirectory(folder);
            string target=Path.Combine(folder,name);
            Transfer.Get(target,a.size,a.digest,offset=>{
                var request=(HttpWebRequest)WebRequest.Create(a.browser_download_url);
                request.Timeout=30000;
                request.ReadWriteTimeout=30000;
                request.UserAgent="PvPlayer/"+current;
                if(offset>0)request.AddRange(offset);
                var response=web.Connect(()=>(HttpWebResponse)request.GetResponse(),30000);
                if(response.ResponseUri.Scheme!=Uri.UriSchemeHttps){
                    response.Close();
                    throw new InvalidDataException("Invalid release redirect");
                }
                return new Transfer.Reply {
                    Body=response.GetResponseStream(), Status=(int)response.StatusCode,
                    Range=response.Headers["Content-Range"], Length=response.ContentLength
                };
            },report,System.Threading.Thread.Sleep);
            return "ready "+tag;
        }
    }
    [STAThread] static int Main(string[] args){
        try{
            if(args.Length==2&&(args[0]=="check"||args[0]=="download")){
                try{
                    var folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"PvPlayer","Updates");
                    using(var output=new StreamWriter(Console.OpenStandardOutput(),new UTF8Encoding(false))){
                        output.AutoFlush=true;
                        output.WriteLine(Check(args[1],args[0]=="download",folder,output.WriteLine));
                    }
                    return 0;
                }catch(WebException ex){
                    using(var response=ex.Response as HttpWebResponse){
                        if(response!=null){
                            int code=(int)response.StatusCode;
                            if(code==429 || (code==403 && (response.Headers["X-RateLimit-Remaining"]=="0" || response.Headers["Retry-After"]!=null)))return 4;
                            if(code>=500)return 5;
                        }
                    }
                    switch(ex.Status){
                        case WebExceptionStatus.ConnectFailure:
                        case WebExceptionStatus.NameResolutionFailure:
                        case WebExceptionStatus.ProxyNameResolutionFailure:
                        case WebExceptionStatus.ConnectionClosed:
                        case WebExceptionStatus.ReceiveFailure:
                        case WebExceptionStatus.SendFailure:return 2;
                        case WebExceptionStatus.Timeout:return 3;
                        default:return 1;
                    }
                }
            }
            if(args.Length==1 && args[0]=="--verify"){
                var types=File.ReadAllLines(Path.Combine(dir,"icons","formats.txt"));
                PlayerDialog.Formats(types,new bool[types.Length],true);return 0;
            }
            if(args.Length==1&&args[0]=="formats"){Associations();return 0;}
        }catch(Exception e){if(args.Length==1 && args[0]=="formats")PlayerDialog.Error("文件关联失败",e.Message);else Console.Error.WriteLine(e.Message);}
        return 1;
    }
}
