// Compile with the same sources as PvIntegration, selecting /main:TransferTests.
// Uses synthetic data offline. --online downloads the official asset but never runs it.
using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Security.Cryptography;

class TransferTests {
    static readonly byte[] bytes=Enumerable.Range(0,350000).Select(x=>(byte)(x%251)).ToArray();
    static string digest;
    static void Assert(bool ok){if(!ok)throw new Exception("Unexpected transfer state");}
    static Transfer.Reply Chunk(long from,int count){
        return new Transfer.Reply {
            Body=new MemoryStream(bytes,(int)from,count),
            Status=from==0?200:206,
            Range="bytes "+from+"-"+(bytes.Length-1)+"/"+bytes.Length,
            Length=bytes.Length-from
        };
    }
    static void Run(string dir){
        var asset=Path.Combine(dir,"fixture.bin");
        using(var h=SHA256.Create())digest="sha256:"+BitConverter.ToString(h.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();
        var temp=asset+"."+digest.Substring(7)+".part";
        var log=new List<string>();
        var delays=new List<int>();
        try{
            Transfer.Get(asset,bytes.Length,digest,offset=>Chunk(offset,offset==0?81000:0),log.Add,delays.Add);
            throw new Exception("Incomplete asset accepted");
        }catch(System.Net.WebException){}
        Assert(!File.Exists(asset)&&new FileInfo(temp).Length==81000);
        Assert(delays.SequenceEqual(new[]{2000,4000,8000}));
        Transfer.Get(asset,bytes.Length,digest,offset=>{
            Assert(offset==81000);return Chunk(offset,bytes.Length-(int)offset);
        },log.Add,delays.Add);
        Assert(File.ReadAllBytes(asset).SequenceEqual(bytes)&&!File.Exists(temp));
        Assert(log.Any(x=>x.StartsWith("progress 350000 350000 "))&&log.Last()=="verify 350000 350000");
        Transfer.Get(asset,bytes.Length,digest,x=>{throw new Exception("Unexpected redownload");},log.Add,delays.Add);
        Console.WriteLine("PASS interrupted, retries, restart, 206, progress, cached");
        File.Delete(asset);
        File.WriteAllBytes(temp,new byte[23]);
        Transfer.Get(asset,bytes.Length,digest,x=>Chunk(0,bytes.Length),log.Add,delays.Add);
        Assert(File.ReadAllBytes(asset).SequenceEqual(bytes));
        File.Delete(asset);
        File.WriteAllBytes(temp,new byte[23]);
        try{
            Transfer.Get(asset,bytes.Length,digest,x=>Chunk(24,bytes.Length-24),log.Add,delays.Add);
            throw new Exception("Wrong range accepted");
        }catch(InvalidDataException){}
        Assert(!File.Exists(asset)&&new FileInfo(temp).Length==23);
        try{
            Transfer.Get(asset,bytes.Length,digest,x=>{
                var reply=Chunk(0,bytes.Length);reply.Length=4;return reply;
            },log.Add,delays.Add);
            throw new Exception("Wrong length accepted");
        }catch(InvalidDataException){}
        Assert(new FileInfo(temp).Length==23);
        int opens=0;
        Transfer.Get(asset,bytes.Length,digest,x=>{opens++;return Chunk(x,bytes.Length-(int)x);},log.Add,delays.Add);
        Assert(opens==2&&File.ReadAllBytes(asset).SequenceEqual(bytes));
        File.Delete(asset);
        try{
            Transfer.Get(asset,bytes.Length,digest,x=>{
                var reply=Chunk(0,bytes.Length);reply.Body=new MemoryStream(new byte[bytes.Length]);return reply;
            },log.Add,delays.Add);
            throw new Exception("Invalid digest accepted");
        }catch(InvalidDataException){}
        Assert(!File.Exists(asset)&&new FileInfo(temp).Length==0);
        Console.WriteLine("PASS ignored range, wrong range, damaged partial, SHA-256 rejection");
        File.Delete(temp);
    }
    static void Main(string[] args){
        string dir=Path.Combine(Path.GetTempPath(),"pv-transfer-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        Run(dir);
        if(args.Length==2&&args[0]=="--resume"){
            // Copy all but the last MiB of a previously verified release.
            // Abort if the server ignores Range to avoid a second full download.
            var file=new FileInfo(args[1]);
            long offset=file.Length-1048576;
            Assert(offset>0);
            string hash;
            using(var sha=SHA256.Create())
            using(var input=file.OpenRead())
                hash=BitConverter.ToString(sha.ComputeHash(input)).Replace("-","").ToLowerInvariant();
            string part=Path.Combine(dir,file.Name+"."+hash+".part");
            using(var output=File.Open(part,FileMode.CreateNew)){
                using(var input=file.OpenRead())input.CopyTo(output);
                output.SetLength(offset);
            }
            bool resumed=false;
            string status=Integration.Check("1.0.0",true,dir,x=>{
                Console.WriteLine(x);
                if(x.StartsWith("progress ")&&!resumed){
                    Assert(long.Parse(x.Split(' ')[1])==offset);
                    resumed=true;
                }
            });
            Assert(resumed&&status.StartsWith("ready v")&&!File.Exists(part));
            Console.WriteLine("PASS real range "+offset+" "+status);
        }else if(args.Length==1&&args[0]=="--online"){
            Console.WriteLine("Official release => "+dir);
            var log=new List<string>();
            string result=Integration.Check("1.0.0",true,dir,x=>{Console.WriteLine(x);log.Add(x);});
            Assert(result.StartsWith("ready v")&&log.Last().StartsWith("verify "));
            Assert(log.Any(x=>x.StartsWith("progress ")&&long.Parse(x.Split(' ')[3])>0));
            Console.WriteLine(result);
        }else Directory.Delete(dir);
    }
}
