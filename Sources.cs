using System;
using System.IO;
using System.Diagnostics;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Collections.Generic;
using D=System.Collections.Generic.Dictionary<string,object>;

class Meter {
 public double Left;
 public DateTime Reset;
 public Meter(double used,DateTime reset) {
  if(used<0||used>100||double.IsNaN(used))throw new InvalidDataException();
  Left=100-used; Reset=reset;
 }
 public string Time(){
  var t=Reset-DateTime.UtcNow;
  if(Reset.Year<2000)return "—";
  if(t.TotalSeconds<=0)return "待刷新";
  if(t.TotalDays>=1)return t.Days+"d "+t.Hours+"h";
  return t.TotalMinutes<1?"<1m":t.Hours+"h "+t.Minutes+"m";
 }
}
class Account {
 public Meter Short,Week;
 public string Status;
 public Account(string s){Status=s;}
}
class Sources {
 public static string Root=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"QuotaLeaf");
 public static string Home(int i){return Path.Combine(Root,"codex"+(i+1));}
 static DateTime Epoch=new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc);
 public static D Json(string s){return new JavaScriptSerializer().Deserialize<D>(s);}
 public static ProcessStartInfo Start(int i,bool login){
  string home=Home(i);
  Directory.CreateDirectory(home);
  string cli=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"OpenAI","Codex","bin","codex.exe");
  if(!File.Exists(cli)){
   cli=null;
   foreach(string dir in Environment.GetEnvironmentVariable("PATH").Split(';')){
    if(!Path.IsPathRooted(dir))continue;
    string p=Path.Combine(dir,"codex.exe");
    if(File.Exists(p)){cli=p;break;}
   }
  }
  if(cli==null)throw new FileNotFoundException();
  var si=new ProcessStartInfo(cli,login?"login":"app-server"){
   UseShellExecute=false,WorkingDirectory=home,CreateNoWindow=!login,
   RedirectStandardInput=!login,RedirectStandardOutput=!login,RedirectStandardError=!login};
  si.EnvironmentVariables["CODEX_HOME"]=home;
  si.EnvironmentVariables.Remove("OPENAI_API_KEY");
  si.EnvironmentVariables.Remove("CODEX_API_KEY");
  return si;
 }
 public static Account Limits(D limits){
  Account a=new Account("无额度数据");
  foreach(string key in new[]{"primary","secondary"}){
   object v;
   if(!limits.TryGetValue(key,out v)||!(v is D))continue;
   D w=(D)v;
   if(w["usedPercent"]==null)continue;
   var m=new Meter(Convert.ToDouble(w["usedPercent"]),w["resetsAt"]==null?Epoch:Epoch.AddSeconds(Convert.ToInt64(w["resetsAt"])));
   int minutes=Convert.ToInt32(w["windowDurationMins"]);
   if(minutes==300)a.Short=m;
   if(minutes==10080)a.Week=m;
  }
  if(a.Short!=null||a.Week!=null)a.Status="";
  return a;
 }
 static D Reply(Process p,int id){
  string s;
  while((s=p.StandardOutput.ReadLine())!=null){
   D r=Json(s);
   if(r.ContainsKey("id")&&Convert.ToString(r["id"])==id.ToString())return (D)r["result"];
  }
  throw new EndOfStreamException();
 }
 public static Account Codex(int i){
  if(!File.Exists(Path.Combine(Home(i),"auth.json")))return new Account("右键登录");
  try{
   using(var p=Process.Start(Start(i,false))){
    p.BeginErrorReadLine();
    try{
     var read=Task.Run(()=>{
      p.StandardInput.WriteLine(@"{""id"":1,""method"":""initialize"",""params"":{""clientInfo"":{""name"":""quotaleaf"",""version"":""0.1.0""}}}");
      Reply(p,1);
      p.StandardInput.WriteLine(@"{""method"":""initialized""}");
      p.StandardInput.WriteLine(@"{""id"":2,""method"":""account/rateLimits/read"",""params"":null}");
      return Limits((D)Reply(p,2)["rateLimits"]);
     });
     if(read.Wait(20000))return read.Result;
     return new Account("查询超时");
    }finally{
     if(!p.HasExited){p.StandardInput.Close();if(!p.WaitForExit(900))p.Kill();}
    }
   }
  }catch{return new Account("查询失败 · 检查登录");}
 }
 public static Account Gemini(D q){
  if(!(bool)q["success"])throw new InvalidDataException();
  long stamp=Convert.ToInt64(q["queriedAt"]);
  DateTime dt=Epoch.AddSeconds(stamp>100000000000L?stamp/1000:stamp).ToLocalTime();
  Account a=new Account("缓存 "+dt.ToString(dt.Date==DateTime.Today?"HH:mm":"MM/dd HH:mm"));
  foreach(D t in (System.Collections.IEnumerable)q["tiers"]){
   string n=(string)t["name"];
   if(!n.StartsWith("agy_gemini_")||t["utilization"]==null)continue;
   DateTime r;
   if(!DateTime.TryParse(Convert.ToString(t["resetsAt"]),out r))r=Epoch;
   var m=new Meter(Convert.ToDouble(t["utilization"]),r.ToUniversalTime());
   if(n=="agy_gemini_five_hour")a.Short=m;
   if(n=="agy_gemini_weekly")a.Week=m;
  }
  if(a.Short==null&&a.Week==null)throw new InvalidDataException();
  return a;
 }
 public static Account Agy(){
  try{
   var path=Path.Combine(Environment.GetEnvironmentVariable("USERPROFILE"),".cc-switch","agy_accounts.json");
   object data=Json(File.ReadAllText(path))["accounts"];
   System.Collections.IEnumerable accounts=data is D?(System.Collections.IEnumerable)((D)data).Values:(System.Collections.IEnumerable)data;
   foreach(D a in accounts)return Gemini((D)a["last_quota"]);
  }catch{}
  return new Account("请在 CC Switch 刷新");
 }
}




